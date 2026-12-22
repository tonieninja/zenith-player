//! Dźwięk prosto ze Spotify dla własnego konta Premium: domyślnie wyłączony, awaria oddaje utwór YouTube.
//! Rozmawia z nim osobny proces, bo librespot przy koncie bez Premium kończy cały program.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ctr::cipher::{KeyIvInit, StreamCipher, StreamCipherSeek};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, Lines};
use tokio::time::timeout;

mod child;
pub use child::run_child;

const SCHEME: &str = "spotify://";
/// Tyle bajtów na początku pliku to własna strona Ogg Spotify, której dekoder nie zna.
pub const HEAD: u64 = 0xa7;
// wektor początkowy wspólny dla wszystkich plików Spotify; tajny jest tylko klucz
const IV: [u8; 16] = [
    0x72, 0xe0, 0x67, 0xfb, 0xdd, 0xcb, 0xcf, 0x77, 0xeb, 0xe8, 0xbc, 0x64, 0x3f, 0x63, 0x0d, 0x93,
];
// jedyny identyfikator, którego sesję Spotify dziś przyjmuje; przekierowanie ma stałe
const CLIENT: &str = "65b708073fc0480ea92a077233ca87bd";
const PORT: u16 = 8898;
const REDIRECT: &str = "http://127.0.0.1:8898/login";
// dłużej kliknięty utwór nie czeka; wtedy gra z YouTube Music
const PATIENCE: Duration = Duration::from_secs(5);
const LOGIN: Duration = Duration::from_secs(25);
const ANSWER: Duration = Duration::from_secs(10);
// adresy pliku wygasają po stronie Spotify
const FRESH: Duration = Duration::from_secs(30 * 60);
const KEPT: usize = 64;

/// Czemu utwór nie zagrał ze Spotify.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    /// Konto bez Premium.
    Premium,
    /// Spotify nie przyjmuje zapisanego logowania.
    Login,
    /// Spotify nie wydaje klucza do utworu: limit albo konto, któremu odcięto starsze odtwarzacze.
    Refused,
    /// Zenith łączy się przez proxy, a librespot przez nie nie umie bezpiecznie.
    Proxy,
    /// Nie ma tego utworu w kraju konta.
    Gone,
    Network,
}

#[derive(Serialize, Deserialize)]
enum Login {
    Token(String),
    Saved(Value),
}

#[derive(Serialize, Deserialize)]
enum Said {
    /// Zalogowany; dane do zapisania na następny raz.
    Ready(Value),
    Track(String, Result<Track, Why>),
    Down(Why),
    Log(String),
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Track {
    pub key: [u8; 16],
    pub urls: Vec<String>,
}

#[derive(Default)]
struct State {
    found: HashMap<String, (Track, Instant)>,
    // utwory, które nie zagrały ze Spotify; do końca sesji idą z YouTube Music
    lost: Vec<String>,
    trouble: Option<(Why, Instant)>,
    fails: u32,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|p| p.into_inner());
    f(g.get_or_insert_default())
}

fn file() -> Option<PathBuf> {
    #[cfg(test)]
    return Some(tests::file());
    #[cfg(not(test))]
    Some(crate::host::data_dir().ok()?.join("spotify-play.bin"))
}

// 0 nieznane, 1 wyłączone, 2 włączone: pytanie pada przy każdym utworze, a zapis zmienia tylko ten moduł
static ON: AtomicU8 = AtomicU8::new(0);

/// Źródło jest włączone, dopóki leży zapisane logowanie.
pub fn on() -> bool {
    if ON.load(Ordering::SeqCst) == 0 {
        set_on(file().is_some_and(|p| p.exists()));
    }
    ON.load(Ordering::SeqCst) == 2
}

fn set_on(on: bool) {
    ON.store(1 + u8::from(on), Ordering::SeqCst);
}

/// Powód, dla którego Spotify teraz nie gra, choć jest włączone.
pub fn trouble() -> Option<Why> {
    match on() && proxied() {
        true => Some(Why::Proxy),
        false => state(|s| s.trouble.map(|t| t.0)).filter(|_| on()),
    }
}

/// TLS, którego librespot używa za proxy, przyjmuje certyfikaty z ujawnionych kluczy, a wprost ominąłby proxy.
fn proxied() -> bool {
    // tu trafia i proxy z Ustawień, i to z Windows
    let set = |k| std::env::var_os(k).is_some_and(|v| !v.is_empty());
    ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
        .into_iter()
        .any(set)
}

/// Id utworu Spotify, z którego jest ta pozycja kolejki.
fn origin(t: &Value) -> Option<&str> {
    let id = |k: &str| t[k].as_str()?.strip_prefix("spotify:track:");
    id("spotify").or_else(|| id("id"))
}

/// Adres dla silnika; None, gdy utwór ma zagrać tak jak bez tego źródła.
pub async fn url(t: &Value) -> Option<String> {
    let id = origin(t).filter(|_| on() && !proxied())?;
    // głośność, karaoke i poprawki utworu poznają go po końcu adresu
    let address = format!("{SCHEME}{id}/{}", t["id"].as_str()?);
    let plays = match state(|s| settled(s, id)) {
        Some(plays) => plays,
        None => {
            // pytanie kończy się samo także wtedy, gdy utwór na nie już nie czeka
            let ask = crate::rt::spawn(ask(id.to_string()));
            matches!(timeout(PATIENCE, ask).await, Ok(Ok(true)))
        }
    };
    plays.then_some(address)
}

/// Czy utwór gra ze Spotify; None, dopóki nikt o niego nie zapytał.
fn settled(s: &State, id: &str) -> Option<bool> {
    // wczytany z wyprzedzeniem utwór zachowuje adres także wtedy, gdy Spotify potem odmówi następnemu
    if s.found.get(id).is_some_and(|t| t.1.elapsed() < FRESH) {
        return Some(true);
    }
    let pause = s.trouble.is_some_and(|t| t.1 > Instant::now());
    (pause || s.lost.iter().any(|l| l == id)).then_some(false)
}

/// Klucz i adresy pliku dla adresu z `url`.
pub fn opened(url: &str) -> Option<Track> {
    let id = url.strip_prefix(SCHEME)?.split('/').next()?;
    state(|s| s.found.get(id).map(|t| t.0.clone()))
}

/// Utwór kolejki spoza YouTube Music, który dostał plik ze Spotify, więc naprawdę mógł zagrać.
pub fn has(id: &str) -> bool {
    let id = id.strip_prefix("spotify:track:").unwrap_or("");
    state(|s| s.found.contains_key(id))
}

/// Strumień nie ruszył: do końca sesji ten utwór idzie z YouTube Music. False, gdy adres nie jest stąd.
pub fn give_up(url: &str) -> bool {
    let Some(id) = url.strip_prefix(SCHEME).and_then(|r| r.split('/').next()) else {
        return false;
    };
    crate::diag::warn(format!("[spotify] {id} does not play, using YouTube Music"));
    state(|s| {
        s.found.remove(id);
        s.lost.push(id.to_string());
    });
    true
}

/// Odszyfrowuje bajty od miejsca `at` w pliku bez pierwszych HEAD bajtów.
pub fn decrypt(key: &[u8; 16], at: u64, data: &mut [u8]) {
    let mut c = ctr::Ctr128BE::<aes::Aes128>::new(key.into(), &IV.into());
    c.seek(at + HEAD);
    c.apply_keystream(data);
}

// jedna rozmowa naraz: Spotify liczy prośby o klucze i po serii odmawia wszystkim
static LIVE: tokio::sync::Mutex<Option<Live>> = tokio::sync::Mutex::const_new(None);

async fn ask(id: String) -> bool {
    let mut live = LIVE.lock().await;
    // ten sam utwór wczytuje się z wyprzedzeniem i rusza, więc odpowiedź mogła już przyjść
    if let Some(plays) = state(|s| settled(s, &id)) {
        return plays;
    }
    let got = talk(&mut live, &id).await;
    let failed = got.as_ref().err().copied();
    if matches!(failed, Some(w) if w != Why::Refused && w != Why::Gone) {
        *live = None;
    }
    if !on() {
        return false;
    }
    state(|s| {
        note(s, failed, Instant::now());
        match got {
            Ok(track) => keep(s, id, track),
            Err(Why::Gone) => s.lost.push(id),
            Err(_) => {}
        }
    });
    failed.is_none()
}

fn keep(s: &mut State, id: String, track: Track) {
    if s.found.len() >= KEPT {
        let oldest = s.found.iter().min_by_key(|t| t.1 .1);
        let oldest = oldest.map(|t| t.0.clone()).unwrap_or_default();
        s.found.remove(&oldest);
    }
    s.found.insert(id, (track, Instant::now()));
}

async fn talk(live: &mut Option<Live>, id: &str) -> Result<Track, Why> {
    if live.as_mut().is_none_or(Live::ended) {
        let saved = file().ok_or(Why::Login)?;
        let read = crate::rt::spawn_blocking(move || crate::secret_store::read_session(&saved));
        let (json, _) = read.await.ok().and_then(Result::ok).ok_or(Why::Login)?;
        let account = serde_json::from_str(&json).map_err(|_| Why::Login)?;
        *live = Some(Live::start(Login::Saved(account)).await?.0);
    }
    let live = live.as_mut().ok_or(Why::Network)?;
    live.send(id).await?;
    let answer = async {
        loop {
            match live.next().await? {
                Said::Track(of, got) if of == id => return got,
                Said::Down(why) => return Err(why),
                _ => {}
            }
        }
    };
    timeout(ANSWER, answer).await.unwrap_or(Err(Why::Network))
}

/// Po porażce cisza, żeby martwe źródło nie opóźniało każdego utworu; brak jednego utworu to nie porażka.
fn note(s: &mut State, failed: Option<Why>, now: Instant) {
    let Some(why) = failed.filter(|w| *w != Why::Gone) else {
        (s.trouble, s.fails) = (None, 0);
        return;
    };
    s.fails += 1;
    let secs = match why {
        Why::Premium | Why::Login => 3600,
        _ => (30u64 << (s.fails - 1).min(5)).min(600),
    };
    s.trouble = Some((why, now + Duration::from_secs(secs)));
}

/// Loguje w przeglądarce i włącza źródło; Ok(false), gdy nowsza próba przejęła logowanie.
pub async fn sign_in(open: impl FnOnce(&str)) -> Result<bool, Why> {
    use crate::spotify_api::{authorize_url, challenge, random, token_answer};
    if proxied() {
        return Err(Why::Proxy);
    }
    let (verifier, state_) = (random(64), random(24));
    // nasłuch rusza przed przeglądarką, żeby szybkie przekierowanie nie trafiło w zamknięty port
    let code = crate::rt::spawn(crate::spotify_auth::spotify_wait_for_code(
        PORT,
        state_.clone(),
        300,
    ));
    let check = challenge(&verifier);
    open(&authorize_url(
        CLIENT,
        REDIRECT,
        "streaming",
        &check,
        &state_,
    ));
    let code = match code.await.map_err(|_| Why::Login)? {
        Ok(code) => code,
        Err(e) if e == "superseded" => return Ok(false),
        Err(e) => {
            crate::diag::warn(format!("[spotify] sign-in: {e}"));
            return Err(Why::Login);
        }
    };
    let form = [
        ("grant_type", "authorization_code"),
        ("code", &*code),
        ("redirect_uri", REDIRECT),
        ("client_id", CLIENT),
        ("code_verifier", &*verifier),
    ];
    let (_, data) = token_answer(&form).await.map_err(|_| Why::Network)?;
    let token = data["access_token"].as_str().ok_or(Why::Login)?;
    enter(token.into()).await.map(|()| true)
}

async fn enter(token: String) -> Result<(), Why> {
    let mut live = LIVE.lock().await;
    let (new, account) = Live::start(Login::Token(token)).await?;
    let path = file().ok_or(Why::Login)?;
    let body = account.to_string();
    let save = move || crate::secret_store::write_session(&path, &body);
    let saved = crate::rt::spawn_blocking(save).await;
    if let Err(e) = saved.map_err(|e| e.to_string()).and_then(|r| r) {
        crate::diag::warn(format!("[spotify] sign-in not saved: {e}"));
        return Err(Why::Login);
    }
    *live = Some(new);
    state(|s| *s = State::default());
    set_on(true);
    Ok(())
}

/// Wyłącza źródło i kasuje logowanie; utwór, który gra, dogrywa do końca.
pub fn sign_out() {
    set_on(false);
    if let Some(Err(e)) = file().filter(|p| p.exists()).map(std::fs::remove_file) {
        crate::diag::warn(format!("[spotify] sign-in not removed: {e}"));
    }
    state(|s| *s = State::default());
    // ponowne zalogowanie mogło się wcisnąć przed to zadanie i ma już własny proces
    crate::rt::spawn(async {
        let mut live = LIVE.lock().await;
        if !on() {
            *live = None;
        }
    });
}

struct Live {
    to: Box<dyn AsyncWrite + Send + Unpin>,
    from: Lines<BufReader<Box<dyn AsyncRead + Send + Unpin>>>,
    child: Option<tokio::process::Child>,
}

impl Live {
    #[cfg(test)]
    fn open() -> std::io::Result<Live> {
        tests::fake()
    }

    #[cfg(not(test))]
    fn open() -> std::io::Result<Live> {
        use std::process::Stdio;
        let mut child = tokio::process::Command::new(std::env::current_exe()?)
            .arg(child::FLAG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let (to, from) = (child.stdin.take(), child.stdout.take());
        let (to, from) = to.zip(from).ok_or(std::io::ErrorKind::BrokenPipe)?;
        Ok(Live {
            to: Box::new(to),
            from: BufReader::new(Box::new(from) as _).lines(),
            child: Some(child),
        })
    }

    /// Zalogowany proces i dane konta do zapisania.
    async fn start(login: Login) -> Result<(Live, Value), Why> {
        let mut live = Live::open().map_err(|e| {
            crate::diag::warn(format!("[spotify] process: {e}"));
            Why::Network
        })?;
        let first = serde_json::to_string(&login).map_err(|_| Why::Login)?;
        live.send(&first).await?;
        let ready = async {
            loop {
                match live.next().await? {
                    Said::Ready(account) => return Ok(account),
                    Said::Down(why) => return Err(why),
                    _ => {}
                }
            }
        };
        let account = timeout(LOGIN, ready).await.unwrap_or(Err(Why::Network))?;
        Ok((live, account))
    }

    fn ended(&mut self) -> bool {
        let child = self.child.as_mut();
        child.is_some_and(|c| !matches!(c.try_wait(), Ok(None)))
    }

    async fn send(&mut self, line: &str) -> Result<(), Why> {
        let line = format!("{line}\n");
        let sent = async {
            self.to.write_all(line.as_bytes()).await?;
            self.to.flush().await
        };
        sent.await.map_err(|_: std::io::Error| Why::Network)
    }

    async fn next(&mut self) -> Result<Said, Why> {
        loop {
            let Ok(Some(line)) = self.from.next_line().await else {
                let code = match &mut self.child {
                    Some(c) => c.wait().await.ok().and_then(|s| s.code()),
                    None => None,
                };
                return Err(left(code));
            };
            match serde_json::from_str(&line) {
                Ok(Said::Log(text)) => crate::diag::warn(format!("[spotify] {text}")),
                Ok(said) => return Ok(said),
                Err(_) => {}
            }
        }
    }
}

/// Koniec procesu bez pożegnania: kodem 1 kończy go librespot, gdy konto nie ma Premium.
fn left(code: Option<i32>) -> Why {
    match code {
        Some(1) => Why::Premium,
        _ => Why::Network,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::VecDeque;
    use tokio::io::duplex;

    type Script = Box<dyn FnMut(&str) -> Option<Said> + Send>;
    /// Kolejne uruchomienia udawanego procesu; None kończy go w środku rozmowy.
    static RUNS: Mutex<VecDeque<Script>> = Mutex::new(VecDeque::new());
    pub(crate) static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    pub(super) fn file() -> PathBuf {
        std::env::temp_dir().join(format!("zenith-spotify-{}.bin", std::process::id()))
    }

    pub(super) fn fake() -> std::io::Result<Live> {
        let mut run = RUNS.lock().unwrap().pop_front().expect("unexpected start");
        let ((to, input), (output, from)) = (duplex(1 << 16), duplex(1 << 16));
        tokio::spawn(async move {
            let (mut lines, mut out) = (BufReader::new(input).lines(), output);
            while let Ok(Some(line)) = lines.next_line().await {
                let Some(said) = run(&line) else { return };
                let line = serde_json::to_string(&said).unwrap() + "\n";
                out.write_all(line.as_bytes()).await.unwrap();
            }
        });
        Ok(Live {
            to: Box::new(to),
            from: BufReader::new(Box::new(from) as _).lines(),
            child: None,
        })
    }

    fn run(f: impl FnMut(&str) -> Option<Said> + Send + 'static) {
        RUNS.lock().unwrap().push_back(Box::new(f));
    }

    pub(crate) fn file_of(url: &str) -> Track {
        Track {
            key: KEY,
            urls: vec![url.into()],
        }
    }

    pub(crate) const KEY: [u8; 16] = [7; 16];

    /// Zalogowane źródło, które dla każdego utworu odpowiada `answer`.
    pub(crate) async fn signed_in(answer: impl Fn(&str) -> Result<Track, Why> + Send + 'static) {
        run(move |line| match line.starts_with('{') {
            true => Some(Said::Ready(json!({ "username": "me" }))),
            false => Some(Said::Track(line.into(), answer(line))),
        });
        enter("token".into()).await.unwrap();
    }

    /// Plik, jaki trzyma Spotify: własna strona na początku i całość zaszyfrowana.
    pub(crate) fn sealed(plain: &[u8]) -> Vec<u8> {
        let mut all = vec![0; HEAD as usize];
        all.extend_from_slice(plain);
        ctr::Ctr128BE::<aes::Aes128>::new(&KEY.into(), &IV.into()).apply_keystream(&mut all);
        all
    }

    fn row(spotify: &str) -> Value {
        json!({ "id": "dQw4w9WgXcQ", "spotify": format!("spotify:track:{spotify}") })
    }

    fn rested() {
        let past = Instant::now();
        state(|s| s.trouble = s.trouble.map(|t| (t.0, past)));
    }

    #[tokio::test]
    async fn only_spotify_tracks_play_from_spotify_and_only_while_it_is_on() {
        let _one = ONE.lock().await;
        sign_out();
        assert_eq!(url(&row("a")).await, None);
        let asked = std::sync::Arc::new(AtomicU8::new(0));
        let n = asked.clone();
        signed_in(move |id| {
            n.fetch_add(1, Ordering::SeqCst);
            match id {
                "far" => Err(Why::Gone),
                id => Ok(file_of(id)),
            }
        })
        .await;
        assert!(on() && file().exists());
        assert_eq!(url(&json!({ "id": "dQw4w9WgXcQ" })).await, None);
        let address = url(&row("a")).await.unwrap();
        assert_eq!(address, "spotify://a/dQw4w9WgXcQ");
        assert_eq!(opened(&address), Some(file_of("a")));
        // utwór bez odpowiednika w YouTube Music gra pod własnym id
        let alone = json!({ "id": "spotify:track:b" });
        assert_eq!(url(&alone).await.unwrap(), "spotify://b/spotify:track:b");
        assert!(has("spotify:track:b") && !has("spotify:track:c"));
        // znany adres i utwór niedostępny w kraju konta nie pytają drugi raz
        for _ in 0..2 {
            assert!(url(&row("a")).await.is_some());
            assert_eq!(url(&row("far")).await, None);
        }
        assert_eq!((asked.load(Ordering::SeqCst), trouble()), (3, None));
        assert!(give_up(&address) && !give_up("http://127.0.0.1/zenith/x/a"));
        assert_eq!((url(&row("a")).await, opened(&address)), (None, None));

        sign_out();
        assert!(!on() && !file().exists());
        assert_eq!((url(&row("b")).await, trouble()), (None, None));
    }

    #[tokio::test]
    async fn a_refusal_and_a_broken_connection_leave_the_song_to_youtube() {
        let _one = ONE.lock().await;
        signed_in(|_| Err(Why::Refused)).await;
        assert_eq!(url(&row("a")).await, None);
        assert_eq!(trouble(), Some(Why::Refused));
        // w przerwie po odmowie nikt nie pyta znowu
        assert_eq!(url(&row("b")).await, None);
        assert_eq!(state(|s| s.fails), 1);
        rested();
        assert_eq!(url(&row("b")).await, None);
        assert_eq!(state(|s| s.fails), 2);
        sign_out();

        // połączenie pada w środku pytania, a po przerwie rusza nowy proces z zapisanym kontem
        run(|line| {
            line.starts_with('{')
                .then(|| Said::Ready(json!({ "username": "me" })))
        });
        enter("token".into()).await.unwrap();
        assert_eq!(url(&row("a")).await, None);
        assert_eq!(trouble(), Some(Why::Network));
        rested();
        run(|line| match line.contains("Saved") && line.contains("me") {
            true => Some(Said::Ready(json!({}))),
            false => Some(Said::Track(line.into(), Ok(file_of(line)))),
        });
        assert!(url(&row("a")).await.is_some());
        assert_eq!(trouble(), None);

        // Premium wygasło
        state(|s| s.found.clear());
        *LIVE.lock().await = None;
        run(|_| Some(Said::Down(Why::Premium)));
        assert_eq!(url(&row("a")).await, None);
        assert_eq!((trouble(), on()), (Some(Why::Premium), true));
        sign_out();
    }

    #[tokio::test]
    async fn an_account_without_premium_never_turns_it_on() {
        let _one = ONE.lock().await;
        sign_out();
        run(|_| Some(Said::Down(Why::Premium)));
        assert_eq!(enter("token".into()).await, Err(Why::Premium));
        assert!(!on() && !file().exists());
        assert_eq!((left(Some(1)), left(Some(0))), (Why::Premium, Why::Network));
    }

    #[test]
    fn failures_in_a_row_are_asked_ever_more_rarely() {
        let (mut s, now) = (State::default(), Instant::now());
        let mut wait = |why| {
            note(&mut s, Some(why), now);
            s.trouble.map_or(0, |t| (t.1 - now).as_secs())
        };
        assert_eq!(
            [(); 6].map(|()| wait(Why::Network)),
            [30, 60, 120, 240, 480, 600]
        );
        assert_eq!(wait(Why::Login), 3600);
        assert_eq!(wait(Why::Gone), 0);
        assert_eq!(wait(Why::Refused), 30);
    }
}
