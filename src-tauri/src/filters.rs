//! Filtry list: ukryte utwory, zablokowani wykonawcy,
//! Treści explicit i artyści muzyki AI.

use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use unicode_normalization::UnicodeNormalization;

pub const BLOCKED_KEY: &str = "zenith_blocked_artists";
pub const HIDDEN_KEY: &str = "zenith_hidden_tracks";
pub const PODCASTS_KEY: &str = "zenith_hide_podcasts";

pub fn blocked() -> Vec<String> {
    crate::prefs::value(BLOCKED_KEY)
        .and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .filter(|s| !s.trim().is_empty())
        .collect()
}

fn words(s: &str) -> String {
    let flat: String = s
        .to_lowercase()
        .nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    flat.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Całe słowa: blokada „Prince” nie łapie „Princess Nokia”, a „Artist • 3M plays” nadal pasuje.
pub fn is_blocked(artist: &str, blocked: &[String]) -> bool {
    let a = format!(" {} ", words(artist));
    blocked.iter().any(|b| {
        let w = words(b);
        !w.is_empty() && a.contains(&format!(" {w} "))
    })
}

pub fn hide_explicit() -> bool {
    crate::prefs::plugin_on("hide-explicit") || crate::prefs::plugin_on("restricted-mode")
}

pub fn hide_podcasts() -> bool {
    crate::prefs::value(PODCASTS_KEY).as_deref() == Some("1")
}

/// Ustawienia czytane raz na całą listę, nie dla każdego utworu.
pub struct Keep {
    hidden: Vec<(String, Option<String>)>,
    blocked: Vec<String>,
    explicit: bool,
    ai: bool,
    pub podcasts: bool,
}

impl Keep {
    pub fn now() -> Self {
        let hidden = crate::prefs::value(HIDDEN_KEY)
            .and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok())
            .unwrap_or_default()
            .iter()
            .filter_map(|h| {
                let id = h["id"].as_str()?.to_string();
                Some((id, h["in"].as_str().map(str::to_string)))
            })
            .collect();
        let blocked = if crate::prefs::plugin_on("block-artists") {
            blocked()
        } else {
            Vec::new()
        };
        Keep {
            hidden,
            blocked,
            explicit: hide_explicit(),
            ai: crate::prefs::plugin_on("skip-ai-music"),
            podcasts: hide_podcasts(),
        }
    }

    /// Bez żadnego filtra nie ma po co przeglądać długiej listy.
    pub fn any(&self) -> bool {
        self.explicit || self.ai || !self.hidden.is_empty() || !self.blocked.is_empty()
    }

    /// Ukryty wszędzie albo tylko w playliście `from`.
    pub fn hidden(&self, id: &str, from: Option<&str>) -> bool {
        self.hidden
            .iter()
            .any(|(h, p)| h == id && p.as_deref().is_none_or(|p| Some(p) == from))
    }

    pub fn keeps(&self, id: &str, artist: &str, explicit: bool, from: Option<&str>) -> bool {
        !self.hidden(id, from)
            && !(self.explicit && explicit)
            && !(!self.blocked.is_empty() && is_blocked(artist, &self.blocked))
    }

    /// Kafelek wykonawcy blokuje się po nazwie, reszta po polu artist.
    pub fn track(&self, t: &Value, from: Option<&str>) -> bool {
        let (who, channel) = if t["type"] == "artist" {
            (&t["title"], &t["id"])
        } else {
            (&t["artist"], &t["artistId"])
        };
        if self.ai && channel.as_str().is_some_and(ai_artist) {
            return false;
        }
        self.keeps(
            t["id"].as_str().unwrap_or(""),
            who.as_str().unwrap_or(""),
            t["explicit"] == true,
            from,
        )
    }

    /// `track` pyta też silnik, a ukryty odcinek otwarty z linku ma grać, więc podcasty odpadają dopiero tutaj.
    pub fn shows(&self, t: &Value, from: Option<&str>) -> bool {
        !(self.podcasts && (t["type"] == "podcast" || t["show"].is_string())) && self.track(t, from)
    }

    /// Półka bez pozycji znika.
    pub fn sections(&self, sections: Vec<Value>) -> Vec<Value> {
        sections
            .into_iter()
            .filter_map(|mut s| {
                if let Some(items) = s["items"].as_array_mut() {
                    items.retain(|t| self.shows(t, None));
                    if items.is_empty() {
                        return None;
                    }
                }
                Some(s)
            })
            .collect()
    }
}

/// Utwór, który kolejka ma przeskoczyć.
// utwory 18+ rozpoznaje tylko po znaczniku z YouTube; dodatkowe pytanie do wyszukiwarki wysyła okno
pub fn skips(track: &Value, from: Option<&str>) -> bool {
    !Keep::now().track(track, from)
}

// --- lista muzyki AI ---

const AI_BASE: &str = "https://ailist.flow-tube.org/v1/aimusic/";
// klucze publiczne listy według key_id; nowy klucz przychodzi z wydaniem aplikacji, stary zostaje do rotacji
const AI_KEYS: [(&str, &str); 1] = [(
    "2026-11",
    "MCowBQYDK2VwAyEAxak9y4JaDG+UjKfl7cDwiaJs+7FjrOM+urMW1YfSuc0=",
)];
const AI_CHECK_MS: u64 = 24 * 3600 * 1000;

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct AiStored {
    version: i64,
    checked_at: u64,
    ids: Vec<String>,
}

fn ai_path() -> Option<std::path::PathBuf> {
    crate::host::data_dir()
        .ok()
        .map(|d| d.join("ailist-aimusic.json"))
}

fn ai_stored() -> Option<AiStored> {
    serde_json::from_slice(&std::fs::read(ai_path()?).ok()?).ok()
}

fn ai_ids() -> &'static Mutex<Option<HashSet<String>>> {
    static IDS: OnceLock<Mutex<Option<HashSet<String>>>> = OnceLock::new();
    IDS.get_or_init(Mutex::default)
}

fn ai_artist(id: &str) -> bool {
    let mut g = ai_ids().lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(|| {
        ai_stored()
            .map(|s| s.ids.into_iter().collect())
            .unwrap_or_default()
    })
    .contains(id)
}

/// Ile haseł ma lista, dla panelu wtyczki.
pub fn ai_list_size() -> usize {
    let mut g = ai_ids().lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(|| {
        ai_stored()
            .map(|s| s.ids.into_iter().collect())
            .unwrap_or_default()
    })
    .len()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Bez znanego klucza i poprawnego podpisu Ed25519 zostaje poprzednia lista.
fn verify_manifest(m: &Value) -> Option<Value> {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let key = AI_KEYS
        .iter()
        .find(|(id, _)| Some(*id) == m["key_id"].as_str())?
        .1;
    let spki = b64.decode(key).ok()?;
    // SPKI Ed25519 to 12 bajtów nagłówka i 32 bajty klucza
    let raw = spki.get(spki.len().checked_sub(32)?..)?;
    let payload = b64.decode(m["payload"].as_str()?).ok()?;
    let sig = b64.decode(m["sig"].as_str()?).ok()?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, raw)
        .verify(&payload, &sig)
        .ok()?;
    let p: Value = serde_json::from_slice(&payload).ok()?;
    (p["list"] == "aimusic" && p["version"].is_i64() && p["snapshot"]["path"].is_string())
        .then_some(p)
}

fn snapshot_path_ok(p: &str) -> bool {
    p.strip_prefix("snapshot/")
        .and_then(|r| r.strip_suffix(".json"))
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

fn channel_id(s: &str) -> bool {
    s.len() == 24
        && s.starts_with("UC")
        && s[2..]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Świeżość listy sprawdzana najwyżej raz na godzinę.
pub fn ai_tick() {
    static TRIED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if !crate::prefs::plugin_on("skip-ai-music") {
        return;
    }
    let now = now_ms();
    if now.saturating_sub(TRIED.load(std::sync::atomic::Ordering::Relaxed)) < 3_600_000 {
        return;
    }
    TRIED.store(now, std::sync::atomic::Ordering::Relaxed);
    crate::rt::spawn(ai_refresh(false));
}

/// Raz na dobę: podpisany manifest, migawka sprawdzona sumą SHA-256; starsza wersja to cofnięcie listy.
pub async fn ai_refresh(force: bool) {
    use sha2::Digest;
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let cur = ai_stored();
    if !force
        && cur
            .as_ref()
            .is_some_and(|c| now_ms().saturating_sub(c.checked_at) < AI_CHECK_MS)
    {
        return;
    }
    if BUSY.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let run = async {
        let http = crate::player::client("", 20, true)?;
        let res = http
            .get(format!("{AI_BASE}manifest.json"))
            .send()
            .await
            .ok()?;
        let m: Value = res.error_for_status().ok()?.json().await.ok()?;
        let m = verify_manifest(&m)?;
        let version = m["version"].as_i64()?;
        let path = ai_path()?;
        if let Some(c) = cur.as_ref().filter(|c| version <= c.version) {
            if version == c.version {
                let fresh = AiStored {
                    version,
                    checked_at: now_ms(),
                    ids: c.ids.clone(),
                };
                let _ = crate::fsx::write_atomic(&path, serde_json::to_vec(&fresh).ok()?);
            }
            return None;
        }
        let snap = m["snapshot"]["path"].as_str()?;
        if !snapshot_path_ok(snap) {
            return None;
        }
        let res = http.get(format!("{AI_BASE}{snap}")).send().await.ok()?;
        let bytes = res.error_for_status().ok()?.bytes().await.ok()?;
        let sum: String = sha2::Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if Some(sum.as_str()) != m["snapshot"]["sha256"].as_str() {
            return None;
        }
        let data: Value = serde_json::from_slice(&bytes).ok()?;
        let ids: Vec<String> = data["block"]["ids"]
            .as_array()?
            .iter()
            .filter_map(|v| v.as_str().filter(|s| channel_id(s)).map(str::to_string))
            .collect();
        let saved = AiStored {
            version,
            checked_at: now_ms(),
            ids: ids.clone(),
        };
        crate::fsx::write_atomic(&path, serde_json::to_vec(&saved).ok()?).ok()?;
        *ai_ids().lock().unwrap_or_else(|e| e.into_inner()) = Some(ids.into_iter().collect());
        Some(())
    };
    let _ = run.await;
    BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_podcasts_leave_the_lists_but_still_play() {
        let keep = Keep {
            hidden: Vec::new(),
            blocked: Vec::new(),
            explicit: false,
            ai: false,
            podcasts: true,
        };
        let show = serde_json::json!({ "id": "MPSPx", "type": "podcast" });
        let episode = serde_json::json!({ "id": "a", "type": "track", "show": "MPSPx" });
        let song = serde_json::json!({ "id": "b", "type": "track", "show": null });
        assert!(!keep.shows(&show, None) && !keep.shows(&episode, None) && keep.shows(&song, None));
        assert!(keep.track(&episode, None));
        let shelves = vec![
            serde_json::json!({ "items": [show] }),
            serde_json::json!({ "items": [episode, song] }),
        ];
        assert_eq!(
            keep.sections(shelves),
            [serde_json::json!({ "items": [song] })]
        );
    }

    #[test]
    fn blocks_whole_words_only() {
        let list = vec!["Prince".to_string()];
        assert!(is_blocked("Prince • 3M plays", &list));
        assert!(!is_blocked("Princess Nokia", &list));
        assert!(is_blocked("Beyoncé & Prince", &list));
        assert!(is_blocked("Bjork", &["Björk".to_string()]));
    }

    #[test]
    fn manifest_needs_a_known_key_and_snapshot_paths_are_strict() {
        assert!(
            verify_manifest(&serde_json::json!({ "key_id": "x", "payload": "", "sig": "" }))
                .is_none()
        );
        assert!(snapshot_path_ok("snapshot/12.json"));
        assert!(!snapshot_path_ok("snapshot/../x.json") && !snapshot_path_ok("snapshot/.json"));
        assert!(channel_id("UCabcdefghijklmnopqrstuv") && !channel_id("UCshort"));
    }
}
