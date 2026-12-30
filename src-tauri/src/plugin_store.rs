use crate::user_plugins::{self, Manifest, PluginInfo};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const FEED: &str =
    "https://github.com/tonieninja/zenith-player/releases/download/plugin-store/store.json";
const LIFE: Duration = Duration::from_secs(600);

#[derive(Deserialize, Clone)]
pub struct Item {
    #[serde(flatten)]
    pub plugin: Manifest,
    code: String,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct Look {
    pub name: String,
    #[serde(default)]
    pub skin: String,
    #[serde(default)]
    pub light: bool,
    pub primary: String,
    pub secondary: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tint: String,
}

#[derive(Deserialize, Clone)]
pub struct File {
    pub plugins: Vec<Item>,
    #[serde(default)]
    pub themes: Vec<Look>,
}

static KEPT: Mutex<Option<(Instant, File)>> = Mutex::new(None);

fn parse(body: &[u8]) -> Result<File, String> {
    let mut f: File = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    f.plugins
        .retain(|i| user_plugins::validate(&i.plugin).is_ok());
    Ok(f)
}

pub async fn file() -> Result<Option<File>, String> {
    let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some((_, f)) = kept.filter(|(at, _)| at.elapsed() < LIFE) {
        return Ok(Some(f));
    }
    let body = match crate::youtube_rules::feed(FEED).await {
        Err(e) if e == "HTTP 404" => return Ok(None),
        body => body?,
    };
    let sig = crate::youtube_rules::feed(&format!("{FEED}.sig")).await?;
    crate::updater::verify(&body, &String::from_utf8_lossy(&sig))?;
    let f = parse(&body)?;
    *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), f.clone()));
    Ok(Some(f))
}

pub async fn install(id: String) -> Result<Vec<PluginInfo>, String> {
    let all = file().await?.ok_or("not in the store")?;
    let item = all
        .plugins
        .into_iter()
        .find(|i| i.plugin.id == id)
        .ok_or("not in the store")?;
    crate::rt::spawn_blocking(move || user_plugins::put(item.plugin, item.code))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_for_a_newer_zenith_is_left_out() {
        let item = |id: &str, min: &str| serde_json::json!({ "id": id, "name": "N", "version": "1.0", "minZenith": min, "code": "1" });
        let body = serde_json::json!({ "plugins": [item("a", "5.0.0"), item("b", "99.0.0")] });
        let got = parse(body.to_string().as_bytes()).unwrap();
        assert_eq!(got.plugins.len(), 1);
        assert_eq!(got.plugins[0].plugin.id, "a");
        assert!(got.themes.is_empty());
        assert!(parse(b"[]").is_err());
    }
}
