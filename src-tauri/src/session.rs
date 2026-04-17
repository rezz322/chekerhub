use anyhow::Result;
use playwright_rs::{Playwright, Browser};
use std::sync::Arc;
use tokio::sync::Mutex;
use reqwest::{Client, header};
use crate::database;

#[derive(Clone)]
pub struct SessionManager {
    pub http_client: Client,
    pub playwright: Arc<Mutex<Option<Playwright>>>,
    pub browser: Arc<Mutex<Option<Browser>>>,
    // Persistent manual session for mapping
    pub chrome_browser: Arc<Mutex<Option<headless_chrome::Browser>>>,
    pub chrome_tab: Arc<Mutex<Option<Arc<headless_chrome::Tab>>>>,
    pub seen_results: Arc<Mutex<std::collections::HashSet<String>>>,
    pub app_handle: Option<tauri::AppHandle>,
    pub db: Option<Arc<database::Db>>,
}

impl SessionManager {
    pub fn new() -> Result<Self> {
        let mut headers = header::HeaderMap::new();
        headers.insert("sec-ch-ua", header::HeaderValue::from_static("\"Chromium\";v=\"124\", \"Google Chrome\";v=\"124\", \"Not-A.Brand\";v=\"99\""));
        headers.insert("sec-ch-ua-mobile", header::HeaderValue::from_static("?0"));
        headers.insert("sec-ch-ua-platform", header::HeaderValue::from_static("\"Windows\""));
        headers.insert("Upgrade-Insecure-Requests", header::HeaderValue::from_static("1"));
        headers.insert(header::USER_AGENT, header::HeaderValue::from_static("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36"));
        headers.insert(header::ACCEPT, header::HeaderValue::from_static("text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8,application/signed-exchange;v=b3;q=0.7"));
        headers.insert("sec-fetch-site", header::HeaderValue::from_static("none"));
        headers.insert("sec-fetch-mode", header::HeaderValue::from_static("navigate"));
        headers.insert("sec-fetch-user", header::HeaderValue::from_static("?1"));
        headers.insert("sec-fetch-dest", header::HeaderValue::from_static("document"));
        headers.insert(header::ACCEPT_LANGUAGE, header::HeaderValue::from_static("en-US,en;q=0.9,ru;q=0.8"));

        let http_client = Client::builder()
            .default_headers(headers)
            .cookie_store(true)
            .build()?;

        Ok(Self {
            http_client,
            playwright: Arc::new(Mutex::new(None)),
            browser: Arc::new(Mutex::new(None)),
            chrome_browser: Arc::new(Mutex::new(None)),
            chrome_tab: Arc::new(Mutex::new(None)),
            seen_results: Arc::new(Mutex::new(std::collections::HashSet::new())),
            app_handle: None,
            db: None,
        })
    }

    pub fn set_context(&mut self, app: tauri::AppHandle, db: Arc<database::Db>) {
        self.app_handle = Some(app);
        self.db = Some(db);
    }

    pub fn inner_db(&self) -> Arc<database::Db> {
        self.db.as_ref().expect("DB not initialized in SessionManager").clone()
    }

    pub fn app_handle(&self) -> &tauri::AppHandle {
        self.app_handle.as_ref().expect("AppHandle not initialized in SessionManager")
    }

    pub async fn get_playwright(&self) -> Result<Playwright> {
        let mut pw_lock = self.playwright.lock().await;
        if let Some(ref pw) = *pw_lock {
            return Ok(pw.clone());
        }

        let pw: Playwright = Playwright::launch().await
            .map_err(|e| anyhow::anyhow!("Failed to launch Playwright driver: {}", e))?;
        
        *pw_lock = Some(pw.clone());
        Ok(pw)
    }

    pub async fn get_browser(&self) -> Result<Browser> {
        let mut browser_lock = self.browser.lock().await;
        if let Some(ref b) = *browser_lock {
            return Ok(b.clone());
        }

        let pw: Playwright = self.get_playwright().await?;
        
        use playwright_rs::LaunchOptions;
        let opts = LaunchOptions::default()
            .headless(false)
            .args(vec![
                "--no-sandbox".to_string(),
                "--disable-setuid-sandbox".to_string(),
                "--disable-dev-shm-usage".to_string(),
                "--disable-gpu".to_string(),
                "--disable-software-rasterizer".to_string(),
                "--start-maximized".to_string(),
            ]);

        let browser: Browser = pw.chromium()
            .launch_with_options(opts)
            .await
            .map_err(|e| anyhow::anyhow!("Failed to launch Chromium: {}", e))?;

        *browser_lock = Some(browser.clone());
        Ok(browser)
    }

    pub fn create_isolated_client(&self) -> Result<Client> {
        let mut headers = header::HeaderMap::new();
        headers.insert("sec-ch-ua", header::HeaderValue::from_static("\"Chromium\";v=\"124\", \"Google Chrome\";v=\"124\", \"Not-A.Brand\";v=\"99\""));
        headers.insert(header::USER_AGENT, header::HeaderValue::from_static("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36"));
        headers.insert(header::ACCEPT, header::HeaderValue::from_static("text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8"));
        headers.insert(header::ACCEPT_LANGUAGE, header::HeaderValue::from_static("en-US,en;q=0.9,ru;q=0.8"));

        Client::builder()
            .default_headers(headers)
            .cookie_store(true)
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()
            .map_err(|e| anyhow::anyhow!(e))
    }

    pub fn get_http(&self) -> &Client {
        &self.http_client
    }

    pub async fn start_training(&self, url: &str, test_login: &str, test_pass: &str) -> Result<String> {
        use headless_chrome::{Browser, LaunchOptionsBuilder};
        
        let browser = Browser::new(
            LaunchOptionsBuilder::default()
                .headless(false)
                .build()
                .map_err(|e| anyhow::anyhow!(e))?
        ).map_err(|e| anyhow::anyhow!(e))?;

        let tab = browser.new_tab().map_err(|e| anyhow::anyhow!(e))?;

        let test_pass_owned = test_pass.to_string();
        let test_login_owned = test_login.to_string();

        let injection = format!(r#"
            (function() {{
                if (window._capturer_active) return;
                window._capturer_active = true;

                const save = (data) => {{
                    const payload = {{
                        ...data,
                        login_page_url: window.location.href,
                        timestamp: Date.now()
                    }};
                    const json = JSON.stringify(payload);
                    window._captured_login = json;
                    try {{ localStorage.setItem('_captured', json); }} catch(e) {{}}
                }};

                const replace = (str) => {{
                    if (typeof str !== 'string') return str;
                    return str.replace(new RegExp('{}', 'g'), '{{{{LOGIN}}}}')
                              .replace(new RegExp('{}', 'g'), '{{{{PASSWORD}}}}');
                }};

                const contains = (str) => {{
                    if (typeof str !== 'string') return false;
                    return str.includes('{}') || str.includes('{}');
                }};

                const oldFetch = window.fetch;
                window.fetch = async function(...args) {{
                    const body = args[1] && args[1].body;
                    if (body) {{
                        let bodyStr = "";
                        if (typeof body === 'string') bodyStr = body;
                        else if (body instanceof URLSearchParams) bodyStr = body.toString();
                        else if (body instanceof FormData) {{
                            const p = new URLSearchParams();
                            for (const [k, v] of body.entries()) p.append(k, v);
                            bodyStr = p.toString();
                        }}
                        if (contains(bodyStr)) {{
                            save({{ url: args[0], body: replace(bodyStr), method: args[1].method || 'POST' }});
                        }}
                    }}
                    return oldFetch.apply(this, args);
                }};

                const oldOpen = XMLHttpRequest.prototype.open;
                const oldSend = XMLHttpRequest.prototype.send;
                XMLHttpRequest.prototype.open = function(m, u) {{
                    this._url = u; this._method = m;
                    return oldOpen.apply(this, arguments);
                }};
                XMLHttpRequest.prototype.send = function(body) {{
                    if (body && contains(body.toString())) {{
                        save({{ url: this._url, body: replace(body.toString()), method: this._method }});
                    }}
                    return oldSend.apply(this, arguments);
                }};

                document.addEventListener('submit', (e) => {{
                    const formData = new FormData(e.target);
                    const p = new URLSearchParams();
                    let found = false;
                    for (const [k, v] of formData.entries()) {{
                        if (contains(v.toString())) found = true;
                        p.append(k, replace(v.toString()));
                    }}
                    if (found) {{
                        save({{ url: e.target.action || window.location.href, body: p.toString(), method: e.target.method || 'POST' }});
                    }}
                }}, true);
            }})();
        "#, test_login_owned, test_pass_owned, test_login_owned, test_pass_owned);

        tab.call_method(headless_chrome::protocol::cdp::Page::AddScriptToEvaluateOnNewDocument {
            source: injection.clone(),
            world_name: None,
            include_command_line_api: Some(false),
            run_immediately: Some(true),
        }).map_err(|e| anyhow::anyhow!(e))?;

        tab.evaluate(&injection, true).map_err(|e| anyhow::anyhow!(e))?;
        tab.navigate_to(url).map_err(|e| anyhow::anyhow!(e))?;

        for _ in 0..120 {
            tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
            if let Ok(val) = tab.evaluate("window._captured_login || localStorage.getItem('_captured')", true) {
                if let Some(json_val) = val.value {
                    if let Ok(s) = serde_json::from_value::<String>(json_val) {
                        if !s.is_empty() && s != "null" {
                            let final_url = tab.get_url();
                            if let Ok(mut map) = serde_json::from_str::<serde_json::Value>(&s) {
                                if let Some(obj) = map.as_object_mut() {
                                    obj.insert("dashboard_url".to_string(), serde_json::Value::String(final_url));
                                    return Ok(serde_json::to_string(&obj).unwrap_or(s));
                                }
                            }
                            return Ok(s);
                        }
                    }
                }
            }
        }
        Err(anyhow::anyhow!("Training timed out."))
    }
}
