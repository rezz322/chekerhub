use scraper::{Html, Selector, ElementRef};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DomNode {
    pub tag: String,
    pub text: Option<String>,
    pub html: String,
    pub path: String,
    pub attr_href: Option<String>,
    pub page_url: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CaptureResult {
    pub nodes: Vec<DomNode>,
    pub styles: String,
}

pub struct Inspector;

impl Inspector {
    pub fn scan(html_content: &str) -> CaptureResult {
        let document = Html::parse_document(html_content);
        let mut nodes = Vec::new();

        // --- Style Capture ---
        let mut styles = String::new();
        let style_selector = Selector::parse("style, link[rel='stylesheet']").unwrap();
        for element in document.select(&style_selector) {
            styles.push_str(&element.html());
            styles.push('\n');
        }
        
        let body_selector = Selector::parse("body").unwrap();
        if let Some(body) = document.select(&body_selector).next() {
            Self::traverse(body, &mut nodes);
        }
        
        // --- Conservative Filtering ---
        // Filter junk tags and short/too long text
        let final_nodes: Vec<DomNode> = nodes.into_iter()
            .filter(|n| {
                let has_text = if let Some(ref t) = n.text {
                    let cleaned = t.trim();
                    !cleaned.is_empty() && cleaned.len() < 500
                } else {
                    false
                };
                has_text || (n.tag == "a" && n.attr_href.is_some())
            })
            .collect();

        CaptureResult {
            nodes: final_nodes,
            styles,
        }
    }

    pub fn extract_data(html: &str, mappings: &[DomNode]) -> std::collections::HashMap<String, String> {
        let document = Html::parse_document(html);
        let mut results = std::collections::HashMap::new();

        for mapping in mappings {
            if let Ok(selector) = Selector::parse(&mapping.path) {
                if let Some(element) = document.select(&selector).next() {
                    // Extract only meaningful text, skipping scripts/styles
                    let value = element.text()
                        .filter(|t| !t.trim().is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                        .trim()
                        .to_string();
                        
                    if !value.is_empty() {
                        let key = mapping.text.clone().unwrap_or_else(|| mapping.path.clone());
                        results.insert(key, value);
                    }
                }
            }
        }
        results
    }

    fn traverse(element: ElementRef, nodes: &mut Vec<DomNode>) {
        let tag = element.value().name().to_string();
        
        // Skip junk tags
        match tag.as_str() {
            "script" | "noscript" | "meta" | "svg" | "path" => return,
            _ => {}
        }

        let id = element.value().id().map(|s| s.to_string());
        let classes: Vec<String> = element.value().classes().map(|s| s.to_string()).collect();
        let href = element.value().attr("href").map(|s| s.to_string());
        let outer_html = element.html();
        
        let current_path = if let Some(ref id_val) = id {
            format!("{}#{}", tag, id_val)
        } else if !classes.is_empty() {
            format!("{}.{}", tag, classes.join("."))
        } else {
            tag.clone()
        };

        let text = element.text().collect::<String>().trim().to_string();
        
        nodes.push(DomNode {
            tag: tag.clone(),
            text: if text.is_empty() { None } else { Some(text) },
            html: outer_html,
            path: current_path,
            attr_href: href,
            page_url: None,
        });

        for child in element.children() {
            if let Some(child_el) = ElementRef::wrap(child) {
                Self::traverse(child_el, nodes);
            }
        }
    }
}
