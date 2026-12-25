use crate::error::{McError, Result};
use crate::net::default_http_client;
use serde_json::json;
use std::collections::BTreeMap;

pub async fn test_connection(bot_token: &str) -> Result<()> {
    if bot_token.trim().is_empty() {
        return Err(McError::Validation("Falta TELEGRAM_BOT_TOKEN".into()));
    }
    let client = default_http_client()?;
    let url = format!("https://api.telegram.org/bot{}/getMe", bot_token.trim());
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(McError::Provider {
            provider: "telegram".into(),
            message: format!("HTTP {}", resp.status()),
        })
    }
}

pub async fn send_message(bot_token: &str, chat_id: &str, text: &str) -> Result<()> {
    if bot_token.trim().is_empty() || chat_id.trim().is_empty() {
        return Err(McError::Validation(
            "Faltan TELEGRAM_BOT_TOKEN o TELEGRAM_CHAT_ID".into(),
        ));
    }
    let client = default_http_client()?;
    let url = format!(
        "https://api.telegram.org/bot{}/sendMessage",
        bot_token.trim()
    );
    let resp = client
        .post(url)
        .json(&json!({
            "chat_id": chat_id.trim(),
            "text": text,
            "disable_web_page_preview": true
        }))
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(McError::Provider {
            provider: "telegram".into(),
            message: format!("HTTP {}", resp.status()),
        })
    }
}

/// Formatea un aviso de episodios agrupado por serie, incluyendo el nombre de la cuenta si `total_users > 1`.
pub fn format_grouped_episodes_notice(
    account_name: &str,
    total_users: usize,
    episodes_by_series: &BTreeMap<String, Vec<String>>,
) -> String {
    let mut lines = Vec::new();
    if total_users > 1 {
        lines.push(format!("Nuevos episodios para {account_name}:"));
    } else {
        lines.push("Nuevos episodios disponibles:".to_string());
    }
    for (series, eps) in episodes_by_series {
        if eps.len() == 1 {
            lines.push(format!("• {series}: {}", eps[0]));
        } else {
            lines.push(format!(
                "• {series} ({} eps): {}",
                eps.len(),
                eps.join(", ")
            ));
        }
    }
    lines.join("\n")
}
