//! Reguły YouTube wydawane osobno od aplikacji: wersje klientów i rozwiązywacz podpisów prosto z yt-dlp.
//! Pakiet podpisuje klucz wydań, a zepsuty sam ustępuje temu, co jest wbudowane.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Map, Value};

const FEED: &str =
    "https://github.com/tonieninja/zenith-player/releases/download/youtube-rules/rules.json";
/// Data tabeli klientów i `ejs` w tym wydaniu (rrrrmmddgg); starszy pakiet cofnąłby je.
const BUILT_IN: u64 = 2026122200;
const MAX: usize = 2 * 1024 * 1024;
/// „0” wyłącza.
pub const ON: &str = "zenith_youtube_rules";
/// Pakiet, po którym nic nie grało; następny musi być nowszy.
const BAD: &str = "zenith_youtube_rules_bad";
const FAILS: u32 = 4;

#[derive(Deserialize)]
struct File {
    rev: u64,
    #[serde(default)]
    clients: HashMap<String, FileClient>,
    solver: Option<Solver>,
}

#[derive(Deserialize)]
struct FileClient {
    version: String,
    user_agent: Option<String>,
    extra: Option<Map<String, Value>>,
}

#[derive(Deserialize)]
pub struct Solver {
    pub lib: String,
    pub core: String,
}

struct Client {
    version: &'static str,
    user_agent: Option<&'static str>,
    extra: Option<Value>,
}

struct Rules {
    rev: u64,
    clients: HashMap<String, Client>,
    solver: Option<Arc<Solver>>,
}

static DIR: OnceLock<PathBuf> = OnceLock::new();
static NOW: RwLock<Option<Rules>> = RwLock::new(None);
static FAILED: AtomicU32 = AtomicU32::new(0);

fn parse(body: &[u8], oldest: u64) -> Result<Rules, String> {
    let f: File = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    if f.rev <= oldest {
        return Err(format!("rules {} are not newer than {oldest}", f.rev));
    }
    // ClientSpec trzyma napisy na stałe; pakiet zmienia się co parę dni, więc wyciek to kilobajt
    let keep = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let clients = f.clients.into_iter().map(|(name, c)| {
        let client = Client {
            version: keep(c.version),
            user_agent: c.user_agent.map(keep),
            extra: c.extra.map(Value::Object),
        };
        (name, client)
    });
    Ok(Rules {
        rev: f.rev,
        clients: clients.collect(),
        solver: f.solver.map(Arc::new),
    })
}

fn oldest() -> u64 {
    let bad = crate::prefs::value(BAD).and_then(|v| v.parse().ok());
    BUILT_IN.max(bad.unwrap_or(0))
}

fn put(rules: Option<Rules>) {
    FAILED.store(0, Ordering::Relaxed);
    *NOW.write().unwrap_or_else(|p| p.into_inner()) = rules;
}

fn rev() -> Option<u64> {
    let now = NOW.read().unwrap_or_else(|p| p.into_inner());
    now.as_ref().map(|r| r.rev)
}

fn on() -> bool {
    crate::prefs::value(ON).as_deref() != Some("0")
}

/// Pakiet z poprzedniego razu, a potem nowy co kilka godzin; pierwsze pytanie czeka, aż start się skończy.
pub fn start(dir: PathBuf) {
    if DIR.set(dir).is_err() {
        return;
    }
    // CI sprawdza pakiet na żywym YouTube, zanim go podpisze
    #[cfg(test)]
    if let Ok(file) = std::env::var("ZENITH_RULES") {
        let body = std::fs::read(file).expect("rules file");
        return put(Some(parse(&body, 0).expect("rules")));
    }
    crate::rt::spawn(async {
        // sprawdzenie podpisu trwa 3 ms, a okno jeszcze się nie pokazało
        if on() {
            put(saved());
        }
        tokio::time::sleep(Duration::from_secs(90)).await;
        loop {
            if on() {
                if let Err(e) = refresh().await {
                    crate::diag::log(format!("[youtube] rules: {e}"));
                }
            }
            tokio::time::sleep(Duration::from_secs(4 * 3600)).await;
        }
    });
}

/// Przełącznik w Ustawieniach działa od razu, nie od następnego startu.
pub fn switched() {
    put(on().then(saved).flatten());
    crate::jsc::forget_scripts();
}

fn files() -> Option<(PathBuf, PathBuf)> {
    let dir = DIR.get()?;
    Some((dir.join("rules.json"), dir.join("rules.json.sig")))
}

fn saved() -> Option<Rules> {
    let (json, sig) = files()?;
    let body = std::fs::read(json).ok()?;
    crate::updater::verify(&body, &std::fs::read_to_string(sig).ok()?).ok()?;
    parse(&body, oldest()).ok()
}

pub(crate) async fn get(url: &str) -> Result<Vec<u8>, String> {
    let http = crate::player::client("ZenithPlayer", 30, true).ok_or("no http client")?;
    let res = http.get(url).send().await.map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status().as_u16()));
    }
    body(res, MAX).await
}

/// Plik z wydania, a bez GitHuba kopia ze strony, bo domenę da się przepiąć; podpis sprawdza wołający.
pub(crate) async fn feed(url: &str) -> Result<Vec<u8>, String> {
    let main = get(url).await;
    if main.is_ok() {
        return main;
    }
    let name = url.rsplit('/').next().unwrap_or_default();
    get(&format!("https://zenithplayer.me/feed/{name}"))
        .await
        .or(main)
}

/// Treść odpowiedzi do `max` bajtów; cudzy serwer nie może zapełnić pamięci.
pub(crate) async fn body(mut res: reqwest::Response, max: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    while let Some(part) = res.chunk().await.map_err(|e| e.without_url().to_string())? {
        if out.len() + part.len() > max {
            return Err("too large".into());
        }
        out.extend_from_slice(&part);
    }
    Ok(out)
}

async fn refresh() -> Result<(), String> {
    let (json, sig_file) = files().ok_or("no folder")?;
    // sam podpis ma 400 bajtów, więc bez zmian nie ma czego pobierać
    let sig = String::from_utf8(feed(&format!("{FEED}.sig")).await?).map_err(|e| e.to_string())?;
    if std::fs::read_to_string(&sig_file).is_ok_and(|old| old == sig) {
        return Ok(());
    }
    // pakiet starszy od wbudowanego albo odrzucony nie wejdzie, więc nie ma po co pobierać go drugi raz
    let seen = json.with_extension("seen");
    if std::fs::read_to_string(&seen).is_ok_and(|old| old == sig) {
        return Ok(());
    }
    let body = feed(FEED).await?;
    crate::updater::verify(&body, &sig)?;
    let rules = parse(&body, oldest().max(rev().unwrap_or(0))).inspect_err(|_| {
        let _ = std::fs::write(&seen, &sig);
    })?;
    crate::fsx::write_atomic(&json, &body).map_err(|e| e.to_string())?;
    crate::fsx::write_atomic(&sig_file, &sig).map_err(|e| e.to_string())?;
    crate::diag::log(format!("[youtube] rules {}", rules.rev));
    if rules.solver.is_some() {
        crate::jsc::forget_scripts();
    }
    put(Some(rules));
    Ok(())
}

/// Nowsza wersja klienta, jego podpis przeglądarki i pola urządzenia.
pub(crate) fn patch(spec: &mut crate::player::ClientSpec) {
    let now = NOW.read().unwrap_or_else(|p| p.into_inner());
    let Some(c) = now.as_ref().and_then(|r| r.clients.get(spec.name)) else {
        return;
    };
    spec.version = c.version;
    if let Some(ua) = c.user_agent {
        spec.user_agent = ua;
    }
    if let Some(extra) = &c.extra {
        spec.extra = extra.clone();
    }
}

pub(crate) fn solver() -> Option<Arc<Solver>> {
    let now = NOW.read().unwrap_or_else(|p| p.into_inner());
    now.as_ref()?.solver.clone()
}

/// Rezygnacja z pakietu, z którym YouTube nie działa; wraca wbudowany zestaw, a ten sam pakiet już nie wejdzie.
pub(crate) fn give_up(why: &str) {
    let Some(rev) = rev() else { return };
    crate::diag::warn(format!("[youtube] rules {rev} dropped: {why}"));
    put(None);
    crate::prefs::put(BAD, &rev.to_string());
}

/// Wynik szukania adresu utworu u wszystkich klientów; kilka porażek pod rząd obciąża pakiet, a nie utwory.
pub(crate) fn outcome(worked: bool) {
    if worked {
        FAILED.store(0, Ordering::Relaxed);
    } else if FAILED.fetch_add(1, Ordering::Relaxed) + 1 >= FAILS {
        give_up("nothing plays");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_newer_package_counts_and_missing_parts_stay_built_in() {
        let body = br#"{"rev": 2026122304, "clients": {"WEB": {"version": "2.9"}}, "other": 1}"#;
        let r = parse(body, BUILT_IN).unwrap();
        assert_eq!(r.clients["WEB"].version, "2.9");
        assert!(r.clients["WEB"].user_agent.is_none() && r.solver.is_none());
        assert!(parse(body, 2026122304).is_err());
        assert!(parse(b"{}", 0).is_err());
    }
}
