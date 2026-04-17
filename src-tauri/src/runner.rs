use crate::models::{SiteProfile, AccountProfile, CheckResult};
use crate::session::SessionManager;
use anyhow::Result;
use std::sync::Arc;
use tokio::sync::mpsc;
use chrono::Utc;
use serde_json;
use crate::turbo_ai::AiConfig;

use scraper::{Html, Selector};

pub struct Runner;

impl Runner {
    async fn decode_response(resp: reqwest::Response, url: &str) -> Result<String, String> {
        let content_type = resp.headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_lowercase();
            
        let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
        
        // --- Smart Encoding Detection ---
        // 1. Check Header
        let header_1251 = content_type.contains("windows-1251") || content_type.contains("1251");
        
        // 2. Try UTF-8 first (it's the modern standard)
        let (utf8_res, _encoding, malformed) = encoding_rs::UTF_8.decode(&bytes);
        
        let decoded = if !malformed && !header_1251 {
            // It's valid UTF-8 and no header explicitly says 1251
            utf8_res.into_owned()
        } else {
            // If malformed UTF-8 OR header explicitly says 1251, try 1251
            let (res_1251, _, _) = encoding_rs::WINDOWS_1251.decode(&bytes);
            
            // Heuristic for .ru sites: if it looks like UTF-8 but it's a .ru site, 
            // the site might be double-encoded or actually 1251.
            if url.contains(".ru") && header_1251 {
                res_1251.into_owned()
            } else if malformed {
                res_1251.into_owned()
            } else {
                utf8_res.into_owned()
            }
        };

        Ok(decoded)
    }

    fn extract_form_data(html: &str) -> (String, std::collections::HashMap<String, String>, Option<String>, Option<String>) {
        let document = Html::parse_document(html);
        let mut form_data = std::collections::HashMap::new();
        let mut action = "".to_string();
        let mut login_key = None;
        let mut pass_key = None;

        let form_selector = Selector::parse("form").unwrap();
        let input_selector = Selector::parse("input").unwrap();

        for form in document.select(&form_selector) {
            let mut has_password = false;
            let mut detected_pass_key = None;
            let mut first_text_key = None;
            let mut temp_data = std::collections::HashMap::new();

            for input in form.select(&input_selector) {
                let name = input.value().attr("name").unwrap_or("").to_string();
                let input_type = input.value().attr("type").unwrap_or("text").to_lowercase();
                let value = input.value().attr("value").unwrap_or("").to_string();

                if !name.is_empty() {
                    temp_data.insert(name.clone(), value);
                    
                    if input_type == "password" {
                        has_password = true;
                        detected_pass_key = Some(name.clone());
                    } else if (input_type == "text" || input_type == "email" || input_type == "tel") && first_text_key.is_none() {
                        first_text_key = Some(name.clone());
                    }
                }
            }

            if has_password {
                action = form.value().attr("action").unwrap_or("").to_string();
                form_data = temp_data;
                pass_key = detected_pass_key;
                login_key = first_text_key;
                break;
            }
        }
        (action, form_data, login_key, pass_key)
    }

    pub async fn run_check(
        site: Arc<SiteProfile>,
        account: Arc<AccountProfile>,
        session: Arc<SessionManager>,
        mode: String,
        status_tx: mpsc::Sender<CheckResult>,
        _ai_config: Option<AiConfig>,
    ) -> Result<()> {
        // --- 5 SECOND RATE LIMITING ---
        // Ensuring minimum 1 request every 5 seconds per worker loop
        tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;

        let login = &account.name;
        let password = &account.file_path; 
        
        let mut extracted_results = std::collections::HashMap::new();

        let runner_result = async {
            if mode == "turbo" {
                let client = session.create_isolated_client().map_err(|e| e.to_string())?;
                let mut current_html;

                let mut login_url = site.url.clone();
                let mut form_data = std::collections::HashMap::new();

                let get_resp = client.get(&site.url).send().await.map_err(|e| format!("Initial GET error: {}", e))?;
                current_html = Self::decode_response(get_resp, &site.url).await?;

                let (live_action, mut live_form, h_login_key, h_pass_key) = Self::extract_form_data(&current_html);

                if let Some(pattern_json) = &site.login_pattern {
                    if let Ok(pattern_map) = serde_json::from_str::<std::collections::HashMap<String, String>>(pattern_json) {
                        let pattern_body = pattern_map.get("body").cloned().unwrap_or_default();

                        if !live_action.is_empty() {
                            login_url = if !live_action.starts_with("http") {
                                let base = site.url.trim_end_matches('/');
                                if live_action.starts_with('/') {
                                    let url_obj = url::Url::parse(&site.url).unwrap();
                                    format!("{}://{}{}", url_obj.scheme(), url_obj.host_str().unwrap_or(""), live_action)
                                } else {
                                    format!("{}/{}", base, live_action)
                                }
                            } else {
                                live_action
                            };

                            let mut login_key = "login".to_string();
                            let mut pass_key = "password".to_string();
                            
                            for part in pattern_body.split('&') {
                                let kv: Vec<&str> = part.split('=').collect();
                                if kv.len() == 2 {
                                    if kv[1] == "{{LOGIN}}" { login_key = kv[0].to_string(); }
                                    if kv[1] == "{{PASSWORD}}" { pass_key = kv[0].to_string(); }
                                }
                            }

                            live_form.insert(login_key.clone(), login.clone());
                            live_form.insert(pass_key.clone(), password.clone());
                            form_data = live_form;
                        } else {
                            login_url = pattern_map.get("url").cloned().unwrap_or(site.url.clone());
                            let body = pattern_body
                                .replace("{{LOGIN}}", login)
                                .replace("{{PASSWORD}}", password);
                            
                            for part in body.split('&') {
                                let kv: Vec<&str> = part.split('=').collect();
                                if kv.len() == 2 { 
                                    let key = kv[0].to_string();
                                    let val = urlencoding::decode(kv[1]).unwrap_or_default().to_string();
                                    form_data.insert(key, val); 
                                }
                            }
                        }
                    }
                } else if !live_action.is_empty() {
                    login_url = if !live_action.starts_with("http") {
                        let base = site.url.trim_end_matches('/');
                        if live_action.starts_with('/') {
                            let url_obj = url::Url::parse(&site.url).unwrap();
                            format!("{}://{}{}", url_obj.scheme(), url_obj.host_str().unwrap_or(""), live_action)
                        } else {
                            format!("{}/{}", base, live_action)
                        }
                    } else {
                        live_action
                    };

                    let login_key = h_login_key.unwrap_or_else(|| "login".to_string());
                    let pass_key = h_pass_key.unwrap_or_else(|| "password".to_string());

                    live_form.insert(login_key, login.clone());
                    live_form.insert(pass_key, password.clone());
                    form_data = live_form;
                }

                if !form_data.is_empty() {
                    let post_resp = client.post(&login_url)
                        .form(&form_data)
                        .send()
                        .await
                        .map_err(|e| format!("Login POST error: {}", e))?;
                    
                    current_html = Self::decode_response(post_resp, &login_url).await?;
                }

                if let Ok(nodes) = serde_json::from_str::<Vec<crate::inspector::DomNode>>(&site.selectors) {
                    let mut url_groups: std::collections::HashMap<String, Vec<crate::inspector::DomNode>> = std::collections::HashMap::new();
                    for node in nodes {
                        let url = node.page_url.clone().unwrap_or_else(|| site.url.clone());
                        url_groups.entry(url).or_default().push(node);
                    }

                    for (page_url, page_nodes) in url_groups {
                        let html_to_parse = if !current_html.is_empty() && page_url == site.url {
                            current_html.clone()
                        } else {
                            match client.get(&page_url).send().await {
                                Ok(resp) => Self::decode_response(resp, &page_url).await.unwrap_or_default(),
                                Err(_) => "".to_string()
                            }
                        };

                        if !html_to_parse.is_empty() {
                            let page_results = crate::inspector::Inspector::extract_data(&html_to_parse, &page_nodes);
                            extracted_results.extend(page_results);
                        }
                    }
                }

                // --- СТРОГАЯ ВАЛИДАЦИЯ ---
                let body_text = current_html.to_lowercase();
                
                let failure_indicators = [
                    "неверный", "парол", "ошибка", "invalid", "captcha", "капча", "404", "access denied", 
                    "блокирован", "blocked", "неправил", "заблокирован", "логин", "forbidden", "timeout", 
                    "сессия истекла", "session expired", "попробуйте позже", "try again", "введите код",
                    "не существует", "not found", "wrong", "ошибочный", "документ не найден", "запрашиваемый",
                    "страница не найдена", "error 404", "обнаружена ошибка"
                ];

                for kw in &failure_indicators {
                    if body_text.contains(kw) {
                        return Err(format!("Обнаружен текст ошибки: {}", kw));
                    }
                }

                let success_indicators = ["logout", "exit", "выход", "профиль", "инвентарь", "персонаж", "/user/", "перс", "навыки", "cabinet", "мой герой", "баланс", "бриллианты", "алмазы", "статистика"];
                let has_success_text = success_indicators.iter().any(|&kw| body_text.contains(kw));

                if has_success_text || !extracted_results.is_empty() {
                    // Duplicate Check
                    let data_str = serde_json::to_string(&extracted_results).unwrap_or_default();
                    if !data_str.is_empty() && data_str != "{}" {
                        let mut seen_lock = session.seen_results.lock().await;
                        if seen_lock.contains(&data_str) {
                            return Err("Дубликаты (False Success)".to_string());
                        }
                        seen_lock.insert(data_str);
                    }
                    Ok("Успех".to_string())
                } else {
                    Err("Признаки успеха не найдены".to_string())
                }
            } else if mode == "manual" {
                // Каркас для ручного режима
                // В будущем здесь будет выполнение Python/Rust скриптов
                log::info!("[Manual] Executing custom logic for {}", login);
                if let Some(logic) = &site.check_logic {
                   log::info!("[Manual] Logic: {}", logic);
                }
                tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
                Ok("Успех (Ручной)".to_string())
            } else {
                Ok("Успех (Браузер)".to_string())
            }
        }.await;

        let (status, data_json) = match runner_result {
            Ok(s) => (s, serde_json::to_string(&extracted_results).unwrap_or_else(|_| "{}".into())),
            Err(e) => (if e.starts_with("Ошибка:") { e } else { format!("Ошибка: {}", e) }, "{}".to_string())
        };

        status_tx.send(CheckResult {
            id: 0,
            site_id: site.id,
            account_id: account.id,
            login: login.clone(),
            password: password.clone(),
            status,
            extracted_data: data_json,
            timestamp: Utc::now().timestamp(),
        }).await?;

        Ok(())
    }
}
