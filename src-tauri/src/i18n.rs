use std::collections::HashMap;
use std::sync::{Arc, Mutex};

macro_rules! files {
    ($($code:literal),*) => {
        [$(($code, include_str!(concat!("../../src/i18n/locales/", $code, ".json")))),*]
    };
}
const FILES: [(&str, &str); 7] = files!("en", "pl", "de", "es", "fr", "pt-BR", "it");

static LANG: Mutex<Option<String>> = Mutex::new(None);
static LAST: Mutex<Option<(String, Arc<Texts>)>> = Mutex::new(None);

pub struct Texts(HashMap<String, String>);

impl Texts {
    fn load(lang: &str) -> Self {
        let mut all = HashMap::new();
        for (_, text) in FILES.iter().filter(|f| f.0 == "en" || f.0 == lang) {
            all.extend(serde_json::from_str::<HashMap<String, String>>(text).unwrap_or_default());
        }
        Self(all)
    }

    pub fn find(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    pub fn get(&self, key: &str) -> &str {
        debug_assert!(self.0.contains_key(key), "no text for {key}");
        self.0.get(key).map_or("", String::as_str)
    }
}

pub fn texts(lang: &str) -> Arc<Texts> {
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    match &*last {
        Some((l, t)) if l == lang => t.clone(),
        _ => {
            let t = Arc::new(Texts::load(lang));
            *last = Some((lang.to_string(), t.clone()));
            t
        }
    }
}

pub fn current() -> Arc<Texts> {
    let saved = || crate::prefs::value("zenith_lang").unwrap_or_default();
    let mut lang = LANG.lock().unwrap_or_else(|e| e.into_inner());
    let lang = lang.get_or_insert_with(saved).clone();
    texts(&lang)
}

pub fn reload() {
    *LANG.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn changed(app: &tauri::AppHandle) {
    *LANG.lock().unwrap_or_else(|e| e.into_inner()) = None;
    crate::label_menus(app);
    crate::thumbbar::relabel(app);
}

#[tauri::command]
pub fn ui_texts(lang: String) -> Result<tauri::ipc::Response, String> {
    let json = serde_json::to_string(&texts(&lang).0).map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(json))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_is_read_and_an_unknown_language_is_english() {
        for (lang, text) in FILES {
            let own: HashMap<String, String> = serde_json::from_str(text).expect(lang);
            let all = Texts::load(lang);
            assert!(own.iter().all(|(k, v)| all.get(k) == v), "{lang}");
        }
        assert_eq!(texts("pl").get("trayQuit"), "Zakończ");
        assert_eq!(texts("xx").get("trayQuit"), "Quit");
    }
}
