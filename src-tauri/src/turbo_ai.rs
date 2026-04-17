use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use anyhow::Result;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DiscoveredPoint {
    pub label: String,
    pub selector: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AiConfig {
    pub provider: String, // "openai" or "ollama"
    pub api_key: Option<String>,
    pub ollama_host: Option<String>,
    pub ollama_model: Option<String>,
}

pub struct TurboAI {
    pub config: AiConfig,
}

impl TurboAI {
    pub fn new(config: AiConfig) -> Self {
        Self { config }
    }

    pub fn minify_html(html_str: &str) -> String {
        let fragment = Html::parse_fragment(html_str);
        let tags = ["form", "input", "button", "select", "label", "span", "div", "p", "a", "h1", "h2", "h3", "td", "th"];
        let mut minified = String::new();

        for tag in tags {
            if let Ok(selector) = Selector::parse(tag) {
                for element in fragment.select(&selector) {
                    let name = element.value().attr("name").unwrap_or("");
                    let id = element.value().attr("id").unwrap_or("");
                    let class = element.value().attr("class").unwrap_or("");
                    let placeholder = element.value().attr("placeholder").unwrap_or("");
                    let text = element.text().collect::<Vec<_>>().join(" ").trim().to_string();

                    if !name.is_empty() || !id.is_empty() || !text.is_empty() || !placeholder.is_empty() {
                        minified.push_str(&format!(
                            "<{tag} id='{id}' name='{name}' class='{class}' placeholder='{placeholder}'>{text}</{tag}>\n",
                            tag = tag, id = id, name = name, class = class, placeholder = placeholder, text = text
                        ));
                    }
                }
            }
        }
        minified
    }

    pub async fn discover_data_points(&self, html: &str) -> Result<Vec<DiscoveredPoint>> {
        let minified = Self::minify_html(html);
        let prompt = format!(
            "Analyze this HTML and find account stats (Level, Gold, VIP, etc.). \
            Return ONLY a valid JSON array of objects with 'label' and 'selector' (CSS selector). \
            Example: [{{ \"label\": \"Level\", \"selector\": \"span.user-level\" }}]. \
            HTML:\n{}",
            minified
        );

        let response = match self.config.provider.as_str() {
            "openai" => self.call_openai(&prompt, true).await?,
            _ => self.call_ollama(&prompt, true).await?,
        };
        
        let points: Vec<DiscoveredPoint> = serde_json::from_str(&response)?;
        Ok(points)
    }

    pub async fn analyze_login(&self, html: &str) -> Result<serde_json::Value> {
        let minified = Self::minify_html(html);
        let prompt = format!(
            "Analyze this HTML and find the login form. Return a JSON object with: \
            'url' (action URL), 'method' (POST/GET), 'fields' (mapping names to 'login' or 'password'). \
            HTML:\n{}",
            minified
        );

        let response = match self.config.provider.as_str() {
            "openai" => self.call_openai(&prompt, true).await?,
            _ => self.call_ollama(&prompt, true).await?,
        };
        
        let plan: serde_json::Value = serde_json::from_str(&response)?;
        Ok(plan)
    }

    async fn call_openai(&self, prompt: &str, is_json: bool) -> Result<String> {
        let api_key = self.config.api_key.as_ref().ok_or_else(|| anyhow::anyhow!("Missing OpenAI API Key"))?;
        let client = reqwest::Client::new();
        let mut body = serde_json::json!({
            "model": "gpt-4o-mini",
            "messages": [
                { "role": "system", "content": "You are a professional web automation assistant. Return only the requested structure." },
                { "role": "user", "content": prompt }
            ]
        });

        if is_json {
            body["response_format"] = serde_json::json!({ "type": "json_object" });
        }

        let resp = client.post("https://api.openai.com/v1/chat/completions")
            .header("Authorization", format!("Bearer {}", api_key))
            .json(&body)
            .send()
            .await?;

        let json: serde_json::Value = resp.json().await?;
        let content = json["choices"][0]["message"]["content"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("OpenAI API error: {:?}", json))?
            .to_string();

        Ok(content)
    }

    async fn call_ollama(&self, prompt: &str, _is_json: bool) -> Result<String> {
        let host = self.config.ollama_host.clone().unwrap_or("http://localhost:11434".to_string());
        let model = self.config.ollama_model.clone().unwrap_or("llama3.2".to_string());
        let client = reqwest::Client::new();
        
        let body = serde_json::json!({
            "model": model,
            "messages": [
                { "role": "system", "content": "You are a professional web automation assistant. Return ONLY valid JSON." },
                { "role": "user", "content": prompt }
            ],
            "stream": false,
            "format": "json"
        });

        let resp = client.post(format!("{}/api/chat", host))
            .json(&body)
            .send()
            .await?;

        let json: serde_json::Value = resp.json().await?;
        let content = json["message"]["content"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("Ollama API error: {:?}", json))?
            .to_string();

        Ok(content)
    }
}
