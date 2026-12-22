//! Tokeny PO robi prawdziwa strona YouTube w osobnym procesie z ukrytym WebView, który żyje kilka sekund.
//! Zależnie od sesji jeden starcza na wszystkie utwory i czeka w zapasie albo każdy film ma własny.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::now_secs;

pub const FLAG: &str = "--po-token";
/// Po tylu sekundach proces kończy się sam, także gdy strona zawisła.
pub const LIFE: u64 = 25;
// bez „token” w nazwie: prefs odrzuca takie klucze jako sekrety, a ten zapis konta nie otwiera
const KEY: &str = "zenith_pot";
// YouTube uznaje stronę na 12 h; odnawiamy wcześniej, żeby token nie padł w środku utworu
const KEPT: u64 = 11 * 3600;
const RENEW: u64 = 6 * 3600;
const CHECK_EVERY: u64 = 30 * 60;
const REST: u64 = 15 * 60;
const MAX_REPLY: u64 = 64 << 10;
// token na film służy jednemu utworowi, a zapas przy każdym nowym idzie na dysk w całości
const MOST: usize = 64;

#[derive(Serialize, Deserialize)]
pub struct Job {
    pub ids: Vec<String>,
    pub dir: PathBuf,
    pub user_agent: String,
    pub proxy: Option<String>,
}

/// Wiersz od procesu: numer z `ids` i token albo powód; sam powód kończy pracę.
#[derive(Serialize, Deserialize, Default)]
pub struct Reply {
    pub i: Option<usize>,
    pub t: Option<String>,
    pub e: Option<String>,
}

type Tokens = HashMap<String, (String, u64)>;

static ON: AtomicBool = AtomicBool::new(false);
static REST_UNTIL: AtomicU64 = AtomicU64::new(0);
static NEXT_CHECK: AtomicU64 = AtomicU64::new(0);
static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Czy YouTube wiąże token strumienia z filmem, osobno dla każdego gościa i konta; drugie pole: powiedziała to strona.
static PER_SONG: LazyLock<Mutex<HashMap<String, (bool, bool)>>> = LazyLock::new(Default::default);

fn per_song(session: &str) -> Option<bool> {
    Some(PER_SONG.lock().ok()?.get(session)?.0)
}

/// `page` to strona YouTube tej sesji, którą silnik i tak pobiera dla innych danych.
pub fn note_page(session: &str, page: &str) {
    if let (Some(yes), Ok(mut all)) = (page_flag(page), PER_SONG.lock()) {
        all.insert(session.into(), (yes, true));
    }
}

fn page_flag(page: &str) -> Option<bool> {
    let (_, flags) = page.split_once("serializedExperimentFlags")?;
    let own = flags.split_once("html5_generate_content_po_token");
    // znak równości bywa zapisany jako \u003d
    Some(own.is_some_and(|(_, v)| v.get(..12).is_some_and(|v| v.contains("true"))))
}

/// Z czym związać token strumienia; dopóki strona nic nie powiedziała, z filmem.
pub fn owner<'a>(video: &'a str, session: &'a str) -> &'a str {
    match per_song(session) {
        Some(false) if !session.is_empty() => session,
        _ => video,
    }
}

/// Zły token psuje cały adres strumienia, więc drugi identyfikator dostaje dopiero następny adres.
pub fn refused(session: &str) {
    if let Ok(mut all) = PER_SONG.lock() {
        let (film, told) = all.entry(session.into()).or_insert((true, false));
        if !*told {
            *film = !*film;
        }
    }
}

fn tokens() -> &'static Mutex<Tokens> {
    static T: OnceLock<Mutex<Tokens>> = OnceLock::new();
    T.get_or_init(|| {
        let saved = crate::prefs::value(KEY).and_then(|s| serde_json::from_str(&s).ok());
        Mutex::new(saved.unwrap_or_default())
    })
}

// w ustawieniach leży skrót, a nie identyfikator konta
fn key(id: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(id))
}

fn find(all: &Tokens, id: &str, now: u64, max_age: u64) -> Option<String> {
    let (token, at) = all.get(&key(id))?;
    (now.checked_sub(*at)? < max_age).then(|| token.clone())
}

fn kept(id: &str, max_age: u64) -> Option<String> {
    find(&*tokens().lock().ok()?, id, now_secs(), max_age)
}

fn keep(id: &str, token: String) {
    let Ok(mut all) = tokens().lock() else {
        return;
    };
    add(&mut all, id, token, now_secs());
    if let Ok(text) = serde_json::to_string(&*all) {
        crate::prefs::put(KEY, &text);
    }
}

fn add(all: &mut Tokens, id: &str, token: String, now: u64) {
    all.retain(|_, (_, at)| now.saturating_sub(*at) < KEPT);
    if all.len() >= MOST {
        let oldest = all.values().map(|(_, at)| *at).min();
        all.retain(|_, (_, at)| Some(*at) != oldest);
    }
    all.insert(key(id), (token, now));
}

/// Po otwarciu bazy; bez tego (testy) tokenów nie ma i nikt na nie nie czeka.
pub fn start() {
    ON.store(true, Ordering::SeqCst);
    crate::rt::spawn(async {
        // pierwsze klatki okna i pierwszy utwór mają pierwszeństwo przed WebView
        tokio::time::sleep(Duration::from_secs(3)).await;
        warm();
    });
}

pub fn ready() -> bool {
    ON.load(Ordering::SeqCst) && now_secs() >= REST_UNTIL.load(Ordering::SeqCst)
}

/// Nowy identyfikator gościa potrzebuje własnego tokenu.
pub fn check_again() {
    NEXT_CHECK.store(0, Ordering::SeqCst);
}

/// Zapas dla gościa i konta, chyba że token jest na film. Coś robi najwyżej raz na pół godziny.
pub fn warm() {
    let now = now_secs();
    if !ready() || NEXT_CHECK.swap(now + CHECK_EVERY, Ordering::SeqCst) > now {
        return;
    }
    crate::rt::spawn(async {
        let mut ids: Vec<String> = crate::player::visitor_data().await.into_iter().collect();
        ids.extend(crate::stream::account_id().await);
        ids.retain(|id| per_song(id) != Some(true));
        fill(ids, RENEW).await;
    });
}

pub async fn mint(id: &str) -> Option<String> {
    if id.is_empty() || id.len() > 2048 || !ON.load(Ordering::SeqCst) {
        return None;
    }
    if let Some(t) = kept(id, KEPT) {
        return Some(t);
    }
    // osobne zadanie, bo wyścig warstw w stream.rs porzuca pytającego, a robota ma zostać na dysku
    let ids = vec![id.to_string()];
    let _ = crate::rt::spawn(fill(ids, KEPT)).await;
    kept(id, KEPT)
}

async fn fill(mut ids: Vec<String>, max_age: u64) {
    let _one = ONE.lock().await;
    ids.retain(|id| kept(id, max_age).is_none());
    if ids.is_empty() || !ready() {
        return;
    }
    let Ok(dir) = crate::host::local_data_dir() else {
        return;
    };
    let job = Job {
        ids,
        dir: dir.join("webview-pot"),
        user_agent: crate::login_nav::user_agent().into(),
        proxy: crate::proxy::url_text(),
    };
    let limit = Duration::from_secs(LIFE + 5);
    let run = tokio::time::timeout(limit, crate::rt::spawn_blocking(move || make(&job)));
    let began = Instant::now();
    let made = match run.await {
        Ok(Ok(Ok(n))) => {
            let ms = began.elapsed().as_millis();
            crate::diag::log(format!("[Zenith] po tokens ready: {n} in {ms} ms"));
            n
        }
        Ok(Ok(Err(e))) => {
            crate::diag::warn(format!("[Zenith] po token page failed: {e}"));
            0
        }
        _ => 0,
    };
    if made == 0 {
        REST_UNTIL.store(now_secs() + REST, Ordering::SeqCst);
    }
}

/// Uruchamia tę samą aplikację z `FLAG` i zapisuje tokeny; zwraca, ile ich przyszło.
fn make(job: &Job) -> Result<usize, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = Command::new(exe)
        .arg(FLAG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let (Some(mut to), Some(from)) = (child.stdin.take(), child.stdout.take()) else {
        return Err("no pipes".into());
    };
    let mut line = serde_json::to_vec(job).map_err(|e| e.to_string())?;
    line.push(b'\n');
    to.write_all(&line)
        .and_then(|_| to.flush())
        .map_err(|e| e.to_string())?;
    let got = read(from, &job.ids);
    // zamknięte wejście kończy proces razem z WebView
    drop(to);
    let _ = child.wait();
    got
}

fn read(from: impl Read, ids: &[String]) -> Result<usize, String> {
    let mut from = BufReader::new(from.take(MAX_REPLY));
    let (mut made, mut line) = (0, String::new());
    // koniec potoku nie wystarcza: na Windows jego uchwyt dziedziczą też procesy WebView2
    for _ in ids {
        line.clear();
        if from.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            break;
        }
        let r: Reply = serde_json::from_str(&line).map_err(|e| e.to_string())?;
        match (r.i.and_then(|i| ids.get(i)), r.t) {
            (Some(id), Some(t)) if valid_token(&t) => {
                keep(id, t);
                made += 1;
            }
            _ => {
                let why: String = r.e.unwrap_or_default().chars().take(160).collect();
                crate::diag::warn(format!("[Zenith] po token mint failed: {why}"));
                if r.i.is_none() {
                    break;
                }
            }
        }
    }
    Ok(made)
}

fn valid_token(t: &str) -> bool {
    (20..=4096).contains(&t.len())
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'=' | b'+' | b'/'))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Tokeny w zapasie i niedziałająca strona na czas `run`.
    pub(crate) async fn with_tokens<T>(
        kept: &[(&str, &str)],
        run: impl std::future::Future<Output = T>,
    ) -> T {
        static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _one = ONE.lock().await;
        let at = now_secs() - KEPT + 60;
        let kept = kept.iter().map(|(id, t)| (key(id), (t.to_string(), at)));
        tokens().lock().unwrap().extend(kept);
        REST_UNTIL.store(now_secs() + 600, Ordering::SeqCst);
        ON.store(true, Ordering::SeqCst);
        let got = run.await;
        ON.store(false, Ordering::SeqCst);
        REST_UNTIL.store(0, Ordering::SeqCst);
        got
    }

    #[test]
    fn junk_tokens_are_refused() {
        assert!(!valid_token("short"));
        assert!(!valid_token(&"a<b".repeat(20)));
        assert!(valid_token(&"Mn0_-=".repeat(10)));
    }

    #[test]
    fn the_page_decides_what_a_token_belongs_to() {
        let page = |f: &str| format!(r#""serializedExperimentFlags":"a=1\u0026{f}""#);
        let on = r"html5_generate_content_po_token\u003dtrue\u0026b=1";
        let off = page(&on.replace("true", "false"));
        assert_eq!(page_flag(&page(on)), Some(true));
        assert_eq!(page_flag(&off), Some(false));
        let other = page("html5_generate_session_po_token=true");
        assert_eq!(page_flag(&other), Some(false));
        assert_eq!(page_flag("<html>consent</html>"), None);

        note_page("old guest", &off);
        assert_eq!(owner("song", "old guest"), "old guest");
        // nowy gość ani inne konto nie dziedziczy odpowiedzi poprzedniego
        assert_eq!(owner("song", "new guest"), "song");
        note_page("", &off);
        assert_eq!(owner("song", ""), "song");
    }

    #[test]
    fn a_refusal_changes_only_a_guess() {
        refused("guessed");
        assert_eq!(owner("song", "guessed"), "guessed");
        refused("guessed");
        assert_eq!(owner("song", "guessed"), "song");
        let on = "serializedExperimentFlags html5_generate_content_po_token=true&other=1";
        note_page("told", on);
        refused("told");
        assert_eq!(owner("song", "told"), "song");
    }

    #[test]
    fn a_long_download_keeps_a_short_list() {
        let mut all = Tokens::new();
        for n in 0..500 {
            add(&mut all, &n.to_string(), "tok".into(), 1000 + n);
        }
        assert_eq!(all.len(), MOST);
        assert!(all.contains_key(&key("499")) && !all.contains_key(&key("400")));
    }

    #[test]
    fn a_token_serves_its_own_id_until_it_gets_old() {
        let all = Tokens::from([(key("guest"), ("tok".to_string(), 1000))]);
        assert_eq!(find(&all, "guest", 1500, 600).as_deref(), Some("tok"));
        assert_eq!(find(&all, "guest", 1600, 600), None);
        assert_eq!(find(&all, "account", 1500, 600), None);
        // zegar cofnięty przed zapis
        assert_eq!(find(&all, "guest", 900, 600), None);
        assert!(!serde_json::to_string(&all).unwrap().contains("guest"));
    }

    #[tokio::test]
    async fn a_kept_token_works_while_the_page_is_off() {
        let run = async { (ready(), mint("kept-token-test").await) };
        let got = with_tokens(&[("kept-token-test", "tok")], run).await;
        assert_eq!(got, (false, Some("tok".into())));
    }

    #[test]
    fn a_page_without_the_client_ends_the_run() {
        let ids = ["a".to_string(), "b".to_string()];
        let said = "{\"e\":\"webpo client missing\"}\n{\"i\":1,\"t\":\"x\"}\n";
        assert_eq!(read(said.as_bytes(), &ids), Ok(0));
        assert!(read(&b"<html>\n"[..], &ids).is_err());
        assert_eq!(read(&b""[..], &ids), Ok(0));
    }
}
