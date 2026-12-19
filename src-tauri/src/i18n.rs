//! Teksty interfejsu: pliki z Weblate leżą w programie raz, a czyta je i okno, i zasobnik, i parser YouTube.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

macro_rules! files {
    ($($code:literal),*) => {
        [$(($code, include_str!(concat!("../../src/i18n/locales/", $code, ".json")))),*]
    };
}
// angielski jest pierwszy, bo wybrany język go nadpisuje
const FILES: [(&str, &str); 7] = files!("en", "pl", "de", "es", "fr", "pt-BR", "it");

static LANG: Mutex<Option<String>> = Mutex::new(None);
static LAST: Mutex<Option<(String, Arc<Texts>)>> = Mutex::new(None);

pub struct Texts(HashMap<String, String>);

impl Texts {
    fn load(lang: &str) -> Self {
        // tłumaczenie z Weblate bywa niepełne; brakujący klucz dostaje angielski tekst
        let mut all = HashMap::new();
        for (_, text) in FILES.iter().filter(|f| f.0 == "en" || f.0 == lang) {
            all.extend(serde_json::from_str::<HashMap<String, String>>(text).unwrap_or_default());
        }
        Self(all)
    }

    /// Klucz, którego może nie być (np. pluginName_ tylko dla części wtyczek).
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

/// Teksty w języku wybranym w ustawieniach, także zanim okno wstanie.
pub fn current() -> Arc<Texts> {
    let saved = || crate::prefs::value("zenith_lang").unwrap_or_default();
    let mut lang = LANG.lock().unwrap_or_else(|e| e.into_inner());
    let lang = lang.get_or_insert_with(saved).clone();
    texts(&lang)
}

/// Język zmieniony w oknie natywnym: następne `current()` czyta go od nowa z ustawień.
pub fn reload() {
    *LANG.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Język zmieniony w ustawieniach: napisy rysowane przez system nie odświeżą się same.
pub fn changed(app: &tauri::AppHandle) {
    *LANG.lock().unwrap_or_else(|e| e.into_inner()) = None;
    crate::label_menus(app);
    crate::thumbbar::relabel(app);
}

/// Wszystkie teksty w jednym języku dla okna.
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
