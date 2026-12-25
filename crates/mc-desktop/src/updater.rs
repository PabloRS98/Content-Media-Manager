use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const GITHUB_RELEASES_LATEST_URL: &str =
    "https://api.github.com/repos/PabloRS98/Content-Media-Manager/releases/latest";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let cleaned = raw.trim().trim_start_matches(['v', 'V']);
        let base = cleaned.split(['-', '+']).next()?;
        let mut parts = base.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next().unwrap_or("0").parse().ok()?;
        let patch = parts.next().unwrap_or("0").parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub release_notes: Option<String>,
    pub download_url: Option<String>,
}

fn pick_asset_url(assets: &[Value], os: &str) -> Option<String> {
    let preferred_exts: &[&str] = match os {
        "windows" => &[".msi", ".exe"],
        "macos" => &[".dmg"],
        _ => &[".appimage", ".deb"],
    };

    for ext in preferred_exts {
        for asset in assets {
            let name = asset
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if name.ends_with(ext) {
                if let Some(url) = asset.get("browser_download_url").and_then(|v| v.as_str()) {
                    return Some(url.to_string());
                }
            }
        }
    }
    None
}

pub fn parse_release_json(current_version: &str, json: &Value, os: &str) -> Option<UpdateInfo> {
    let tag = json.get("tag_name").and_then(|v| v.as_str())?;
    let latest_sv = SemVer::parse(tag)?;
    let current_sv = SemVer::parse(current_version)?;
    let release_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or("https://github.com/PabloRS98/Content-Media-Manager/releases/latest")
        .to_string();
    let release_notes = json
        .get("body")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let download_url = json
        .get("assets")
        .and_then(|v| v.as_array())
        .and_then(|assets| pick_asset_url(assets, os));

    Some(UpdateInfo {
        current_version: current_version.trim_start_matches(['v', 'V']).to_string(),
        latest_version: tag.trim_start_matches(['v', 'V']).to_string(),
        has_update: latest_sv > current_sv,
        release_url,
        release_notes,
        download_url,
    })
}

pub async fn check_for_updates(current_version: &str) -> Result<UpdateInfo, String> {
    let client = reqwest::Client::builder()
        .user_agent(format!("MediaCatalog-Desktop/{current_version}"))
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| format!("Error creando cliente HTTP: {e}"))?;

    let resp = client
        .get(GITHUB_RELEASES_LATEST_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Error consultando GitHub Releases: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub Releases devolvió HTTP {}", resp.status()));
    }

    let json: Value = resp
        .json()
        .await
        .map_err(|e| format!("JSON inválido de GitHub Releases: {e}"))?;

    parse_release_json(current_version, &json, std::env::consts::OS)
        .ok_or_else(|| "No se pudo extraer versión semver de la release".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn semver_parsing_and_comparison() {
        assert_eq!(
            SemVer::parse("v2.0.0"),
            Some(SemVer {
                major: 2,
                minor: 0,
                patch: 0
            })
        );
        assert_eq!(
            SemVer::parse("2.1.3-beta.1"),
            Some(SemVer {
                major: 2,
                minor: 1,
                patch: 3
            })
        );
        assert!(SemVer::parse("v2.1.0").unwrap() > SemVer::parse("2.0.9").unwrap());
        assert!(SemVer::parse("2.0.0").unwrap() == SemVer::parse("v2.0.0").unwrap());
        assert_eq!(SemVer::parse("invalid"), None);
        assert_eq!(SemVer::parse("1.2.3.4"), None);
    }

    #[test]
    fn parse_release_json_detects_update_and_picks_os_asset() {
        let payload = json!({
            "tag_name": "v2.1.0",
            "html_url": "https://github.com/PabloRS98/Content-Media-Manager/releases/tag/v2.1.0",
            "body": "Mejoras de rendimiento",
            "assets": [
                {
                    "name": "MediaCatalog_2.1.0_x64.msi",
                    "browser_download_url": "https://example.com/app.msi"
                },
                {
                    "name": "MediaCatalog_2.1.0_amd64.deb",
                    "browser_download_url": "https://example.com/app.deb"
                },
                {
                    "name": "MediaCatalog_2.1.0_aarch64.dmg",
                    "browser_download_url": "https://example.com/app.dmg"
                }
            ]
        });

        let win = parse_release_json("2.0.0", &payload, "windows").unwrap();
        assert!(win.has_update);
        assert_eq!(win.latest_version, "2.1.0");
        assert_eq!(
            win.download_url.as_deref(),
            Some("https://example.com/app.msi")
        );

        let mac = parse_release_json("2.1.0", &payload, "macos").unwrap();
        assert!(!mac.has_update);
        assert_eq!(
            mac.download_url.as_deref(),
            Some("https://example.com/app.dmg")
        );

        let linux = parse_release_json("2.0.0", &payload, "linux").unwrap();
        assert_eq!(
            linux.download_url.as_deref(),
            Some("https://example.com/app.deb")
        );
    }
}
