use std::sync::{Arc, Mutex};

macro_rules! files {
    ($($code:literal $name:literal),* $(,)?) => {
        &[$(($code, $name, include_bytes!(concat!(env!("OUT_DIR"), "/", $code, ".z")))),*]
    };
}
static FILES: &[(&str, &str, &[u8])] = files!(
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
    "cs" "Čeština",
    "hu" "Magyar",
    "ro" "Română",
    "sv" "Svenska",
    "el" "Ελληνικά",
    "da" "Dansk",
    "nb" "Norsk bokmål",
    "fi" "Suomi",
);
static KEYS: &[&str] = &include!(concat!(env!("OUT_DIR"), "/keys.rs"));

pub fn languages() -> impl Iterator<Item = (&'static str, &'static str)> {
    FILES.iter().map(|f| (f.0, f.1))
}

pub fn chosen() -> String {
    let saved = crate::prefs::value("zenith_lang").filter(|l| !l.is_empty());
    saved.unwrap_or_else(|| pick(sys_locale::get_locales()).into())
}

fn pick(wanted: impl Iterator<Item = String>) -> &'static str {
    let base = |c: &str| c.split(['-', '_']).next().unwrap_or("").to_lowercase();
    for tag in wanted {
        let tag = tag.to_lowercase();
        let traditional = ["hant", "tw", "hk", "mo"].iter().any(|r| tag.contains(r));
        let hit = languages()
            .map(|l| l.0)
            .find(|code| match base(&tag).as_str() {
                "zh" => *code == if traditional { "zh-TW" } else { "zh-CN" },
                "no" | "nn" => *code == "nb",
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

pub struct Texts(String, Vec<u32>);

impl Texts {
    fn load(lang: &str) -> Self {
        let file = FILES.iter().find(|f| f.0 == lang).unwrap_or(&FILES[0]);
        let all = crate::unpack(file.2);
        let ends = all.match_indices('\0').map(|(at, _)| at as u32).collect();
        Self(all, ends)
    }

    pub fn find(&self, key: &str) -> Option<&str> {
        let i = KEYS.binary_search(&key).ok()?;
        let from = if i == 0 {
            0
        } else {
            self.1[i - 1] as usize + 1
        };
        Some(&self.0[from..self.1[i] as usize])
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

pub fn current() -> Arc<Texts> {
    texts(&lang())
}

fn lang() -> String {
    LANG.lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(chosen)
        .clone()
}

pub fn upper(text: &str) -> String {
    caps(text, &lang())
}

fn caps(text: &str, lang: &str) -> String {
    match lang {
        "tr" => text.replace('i', "İ").to_uppercase(),
        "el" => {
            let bare = |c: char| {
                "ΆΈΉΊΌΎΏ"
                    .chars()
                    .position(|a| a == c)
                    .and_then(|i| "ΑΕΗΙΟΥΩ".chars().nth(i))
                    .unwrap_or(c)
            };
            text.to_uppercase().chars().map(bare).collect()
        }
        _ => text.to_uppercase(),
    }
}

pub fn reload() {
    *LANG.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn every_file_is_read_and_an_unknown_language_is_english() {
        for (lang, ..) in FILES {
            let text = std::fs::read_to_string(format!("../src/i18n/locales/{lang}.json")).unwrap();
            let own: HashMap<String, String> = serde_json::from_str(&text).expect(lang);
            let all = Texts::load(lang);
            assert!(own.iter().all(|(k, v)| all.get(k) == v), "{lang}");
        }
        let one = |tag: &str| pick(std::iter::once(tag.to_string()));
        assert_eq!(
            (one("pl-PL"), one("pt-PT"), one("de_AT.UTF-8")),
            ("pl", "pt-BR", "de")
        );
        assert_eq!(one("eo"), "en");
        assert_eq!((one("nn-NO"), one("no"), one("nb-NO")), ("nb", "nb", "nb"));
        assert_eq!(
            (one("zh-Hans-SG"), one("zh-HK"), one("zh-Hant-MO")),
            ("zh-CN", "zh-TW", "zh-TW")
        );
        assert!(languages().all(|(code, _)| crate::lyrics::Lang::of(code).code == code));
        let list = ["eo", "fr-CA", "pl"].map(String::from);
        assert_eq!(pick(list.into_iter()), "fr");
        assert_eq!(texts("pl").get("trayQuit"), "Zakończ");
        assert_eq!(texts("xx").get("trayQuit"), "Quit");
        assert_eq!(
            (caps("Listelerin ısı", "tr"), caps("Οι λίστες σας", "el")),
            ("LİSTELERİN ISI".into(), "ΟΙ ΛΙΣΤΕΣ ΣΑΣ".into())
        );
        assert_eq!(caps("listy ż", "pl"), "LISTY Ż");
    }
}
