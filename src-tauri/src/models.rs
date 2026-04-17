use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct SiteProfile {
    pub id: i64,
    pub name: String,
    pub url: String,
    pub login_url: String,
    pub selectors: String, // JSON string (Old mapping)
    pub captcha_config: String, // JSON string
    pub login_pattern: Option<String>, // Captured login pattern JSON
    pub check_mode: String, // "ai" or "manual"
    pub check_logic: Option<String>, // User-defined code or script path
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Selectors {
    pub username_field: String,
    pub password_field: String,
    pub submit_button: String,
    pub success_indicator: String,
    pub data_points: Vec<DataPoint>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DataPoint {
    pub label: String,
    pub selector: String,
    pub attribute: Option<String>, // if None, use text()
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct AccountProfile {
    pub id: i64,
    pub site_id: i64,
    pub name: String,
    pub file_path: String,
    pub delimiter: String,
    pub mapping: String, // JSON index mapping
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct CheckResult {
    pub id: i64,
    pub site_id: i64,
    pub account_id: i64,
    pub login: String,
    pub password: String,
    pub status: String, // Success, Failed, Error, Captcha
    pub extracted_data: String, // JSON
    pub timestamp: i64,
}
