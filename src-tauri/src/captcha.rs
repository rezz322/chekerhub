use serde::{Deserialize, Serialize};
use anyhow::Result;
use async_trait::async_trait;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum CaptchaStatus {
    Solved(String),
    Failed,
    ManualRequired(String), // URL or Base64 of image
}

#[async_trait]
pub trait CaptchaSolver: Send + Sync {
    async fn solve(&self, captcha_data: CaptchaData) -> Result<CaptchaStatus>;
}

pub struct CaptchaData {
    pub site_url: String,
    pub image_b64: Option<String>,
    pub site_key: Option<String>,
}

pub struct TwoCaptchaSolver {
    pub api_key: String,
}

#[async_trait]
impl CaptchaSolver for TwoCaptchaSolver {
    async fn solve(&self, _data: CaptchaData) -> Result<CaptchaStatus> {
        // Implementation for 2Captcha API would go here
        // For now, placeholder or error if not configured
        Ok(CaptchaStatus::Failed)
    }
}

pub struct ManualSolver;

#[async_trait]
impl CaptchaSolver for ManualSolver {
    async fn solve(&self, _data: CaptchaData) -> Result<CaptchaStatus> {
        // This will be handled by the runner asking the frontend via events
        Ok(CaptchaStatus::ManualRequired("Manual input needed".into()))
    }
}

pub struct OllamaSolver {
    pub model: String,
    pub host: String,
    pub prompt_type: String, // "text" or "logic"
    pub object_name: Option<String>,
}

#[async_trait]
impl CaptchaSolver for OllamaSolver {
    async fn solve(&self, data: CaptchaData) -> Result<CaptchaStatus> {
        let Some(image_b64) = data.image_b64 else {
            return Ok(CaptchaStatus::Failed);
        };

        let prompt = match self.prompt_type.as_str() {
            "logic" => {
                let obj = self.object_name.as_deref().unwrap_or("the requested object");
                format!("Look at the grid in the image. Which squares contain {}? Give me the coordinates or numbers of the squares.", obj)
            },
            _ => "Analyze this image and transcribe all alphanumeric characters you see. Ignore background noise, lines, and dots. Output ONLY the characters.".to_string(),
        };

        let client = reqwest::Client::new();
        let url = format!("{}/api/generate", self.host.trim_end_matches('/'));

        let payload = serde_json::json!({
            "model": self.model,
            "prompt": prompt,
            "stream": false,
            "images": [image_b64]
        });

        let resp = client.post(&url)
            .json(&payload)
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("Ollama connection error: {}", e))?;

        if !resp.status().is_success() {
            return Err(anyhow::anyhow!("Ollama error: {}", resp.status()));
        }

        let json: serde_json::Value = resp.json().await.map_err(|e| anyhow::anyhow!("Ollama response error: {}", e))?;
        
        if let Some(response_text) = json["response"].as_str() {
            let cleaned = response_text.trim().to_string();
            if cleaned.is_empty() {
                Ok(CaptchaStatus::Failed)
            } else {
                Ok(CaptchaStatus::Solved(cleaned))
            }
        } else {
            Ok(CaptchaStatus::Failed)
        }
    }
}
