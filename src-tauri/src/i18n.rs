//! Teksty interfejsu: pliki języków leżą w programie raz, a czyta je i okno, i zasobnik, i parser YouTube.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

macro_rules! files {
    ($($code:literal $name:literal),* $(,)?) => {
        &[$(($code, $name, include_str!(concat!("../../src/i18n/locales/", $code, ".json")))),*]
    };
}
// nazwy we własnym języku, bo ktoś, kto nie zna bieżącego, musi znaleźć swój; angielski pierwszy, bo wybrany go nadpisuje
const FILES: &[(&str, &str, &str)] = files!(
    "en" "English",
    "pl" "Polski",
    "de" "Deutsch",
    "es" "Español",
    "fr" "Français",
    "pt-BR" "Português (Brasil)",
    "it" "Italiano",
    "vi" "Tiếng Việt",
    "ko" "한국어",
    "hi" "हिन्दी",
    "ja" "日本語",
    "zh-CN" "简体中文",
    "zh-TW" "繁體中文",
    "ru" "Русский",
    "uk" "Українська",
    "tr" "Türkçe",
    "id" "Bahasa Indonesia",
    "th" "ไทย",
    "ar" "العربية",
    "nl" "Nederlands",
);

/// Kod i nazwa każdego języka, w kolejności listy w ustawieniach.
pub fn languages() -> impl Iterator<Item = (&'static str, &'static str)> {
    FILES.iter().map(|f| (f.0, f.1))
}

/// Język z ustawień, a przed pierwszym wyborem pierwszy z języków systemu, który znamy.
pub fn chosen() -> String {
    let saved = crate::prefs::value("zenith_lang").filter(|l| !l.is_empty());
    saved.unwrap_or_else(|| pick(sys_locale::get_locales()).into())
}

fn pick(wanted: impl Iterator<Item = String>) -> &'static str {
    let base = |c: &str| c.split(['-', '_']).next().unwrap_or("").to_lowercase();
    for tag in wanted {
        let tag = tag.to_lowercase();
        // zh-HK i zh-MO piszą tradycyjnie, jak zh-TW
        let traditional = ["hant", "tw", "hk", "mo"].iter().any(|r| tag.contains(r));
        let hit = languages()
            .map(|l| l.0)
            .find(|code| match base(&tag).as_str() {
                "zh" => *code == if traditional { "zh-TW" } else { "zh-CN" },
                b => base(code) == b,
            });
        if let Some(code) = hit {
            return code;
        }
    }
    "en"
}

static LANG: Mutex<Option<String>> = Mutex::new(None);
static LAST: Mutex<Option<(String, Arc<Texts>)>> = Mutex::new(None);

/// Posortowane po kluczu: tablica haszująca na te same teksty zajmowała trzy razy więcej.
pub struct Texts(Vec<(Box<str>, Box<str>)>);

impl Texts {
    fn load(lang: &str) -> Self {
        // brakujący klucz dostaje angielski tekst
        let mut all = HashMap::new();
        for (_, _, text) in FILES.iter().filter(|f| f.0 == "en" || f.0 == lang) {
            all.extend(serde_json::from_str::<HashMap<String, String>>(text).unwrap_or_default());
        }
        let mut all: Vec<_> = all.into_iter().map(|(k, v)| (k.into(), v.into())).collect();
        all.sort_unstable();
        Self(all)
    }

    /// Klucz, którego może nie być (np. pluginName_ tylko dla części wtyczek).
    pub fn find(&self, key: &str) -> Option<&str> {
        let at = self.0.binary_search_by(|(k, _)| (**k).cmp(key)).ok()?;
        Some(&self.0[at].1)
    }

    pub fn get(&self, key: &str) -> &str {
        let text = self.find(key);
        debug_assert!(text.is_some(), "no text for {key}");
        text.unwrap_or("")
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
    let mut lang = LANG.lock().unwrap_or_else(|e| e.into_inner());
    let lang = lang.get_or_insert_with(chosen).clone();
    texts(&lang)
}

/// Język zmieniony w oknie: następne `current()` czyta go od nowa z ustawień.
pub fn reload() {
    *LANG.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_is_read_and_an_unknown_language_is_english() {
        for (lang, _, text) in FILES {
            let own: HashMap<String, String> = serde_json::from_str(text).expect(lang);
            let all = Texts::load(lang);
            assert!(own.iter().all(|(k, v)| all.get(k) == v), "{lang}");
        }
        let one = |tag: &str| pick(std::iter::once(tag.to_string()));
        assert_eq!(
            (one("pl-PL"), one("pt-PT"), one("de_AT.UTF-8")),
            ("pl", "pt-BR", "de")
        );
        assert_eq!(one("eo"), "en");
        assert_eq!(
            (one("zh-Hans-SG"), one("zh-HK"), one("zh-Hant-MO")),
            ("zh-CN", "zh-TW", "zh-TW")
        );
        // każdy język interfejsu ma swój wiersz z krajem i hl dla YouTube Music
        assert!(languages().all(|(code, _)| crate::lyrics::Lang::of(code).code == code));
        let list = ["eo", "fr-CA", "pl"].map(String::from);
        assert_eq!(pick(list.into_iter()), "fr");
        assert_eq!(texts("pl").get("trayQuit"), "Zakończ");
        assert_eq!(texts("xx").get("trayQuit"), "Quit");
    }
}
