use std::sync::{Arc, Mutex, OnceLock};

use futures_util::FutureExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;

macro_rules! re {
    ($s:expr) => {{
        static R: crate::lyrics::Pattern = crate::lyrics::Pattern::new($s);
        R.get()
    }};
}

/// Wzorzec powstaje przy użyciu i znika po `KEEP`: razem trzymały 0,8 MB, a pracują tylko przy zmianie utworu.
pub(crate) struct Pattern {
    text: &'static str,
    live: Mutex<Option<Arc<regex::Regex>>>,
}

static BUILT: Mutex<Vec<&'static Pattern>> = Mutex::new(Vec::new());
const KEEP: std::time::Duration = std::time::Duration::from_secs(15);

impl Pattern {
    pub(crate) const fn new(text: &'static str) -> Self {
        Self {
            text,
            live: Mutex::new(None),
        }
    }

    pub(crate) fn get(&'static self) -> Arc<regex::Regex> {
        let mut live = self.live.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(r) = &*live {
            return r.clone();
        }
        let r = live.insert(Arc::new(rx(self.text))).clone();
        drop(live);
        let mut built = BUILT.lock().unwrap_or_else(|p| p.into_inner());
        if built.is_empty() {
            crate::rt::spawn(async {
                tokio::time::sleep(KEEP).await;
                forget();
            });
        }
        built.push(self);
        r
    }
}

fn forget() {
    let built = std::mem::take(&mut *BUILT.lock().unwrap_or_else(|p| p.into_inner()));
    for p in built {
        *p.live.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }
}

/// Bez leniwego automatu: pamięć na jego stany (do 40 KB na wzorzec) zostawała na zawsze, a teksty są tu krótkie.
pub(crate) fn rx(pattern: &str) -> regex::Regex {
    regex::RegexBuilder::new(pattern)
        .dfa_size_limit(0)
        .build()
        .expect("stały wzorzec")
}

mod auto;
pub(crate) mod http;
pub(crate) mod matching;
mod musixmatch;
pub(crate) mod own_file;
pub(crate) mod parse;
mod reasons;
mod sources;
pub mod studio;
mod youtube;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub time: f64,
    pub text: String,
    /// Drugi głos w duecie, rysowany po prawej.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub right: bool,
    /// Chórki śpiewane w tle tej linii.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg: Option<String>,
    /// Czasy słów: (sekunda od początku linii, ile znaków już zaśpiewano), znaki liczone jak w JS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<Vec<(f64, usize)>>,
    /// Czasy słów chórków, też od początku linii.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_words: Option<Vec<(f64, usize)>>,
}

pub(crate) fn line(time: f64, text: &str) -> Line {
    Line {
        time,
        text: text.to_string(),
        ..Line::default()
    }
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LyricsResult {
    pub provider: String,
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub synced: Option<Vec<Line>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub match_score: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failures: Option<Vec<Failure>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upgraded_from: Option<String>,
    // żadne źródło nie odpowiedziało (brak sieci, limity): to nie „brak tekstu”, więc okno pyta ponownie
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unreachable: bool,
    // utwór ma tekst we własnym pliku, więc okno dodaje go do listy źródeł
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub own_file: bool,
}

impl LyricsResult {
    pub(crate) fn synced(provider: &str, lines: Vec<Line>, score: Option<i32>) -> Self {
        Self {
            provider: provider.into(),
            synced: Some(lines),
            match_score: score,
            ..Default::default()
        }
    }

    pub(crate) fn plain(provider: &str, text: String, score: Option<i32>) -> Self {
        Self {
            provider: provider.into(),
            text: Some(text),
            match_score: score,
            ..Default::default()
        }
    }

    pub(crate) fn has_synced(&self) -> bool {
        self.synced.as_ref().is_some_and(|s| !s.is_empty())
    }

    pub(crate) fn has_text(&self) -> bool {
        self.text.as_ref().is_some_and(|t| !t.is_empty())
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Failure {
    pub provider: String,
    pub reason: String,
    // źródło nie odpowiedziało wcale (brak połączenia, limit czasu), więc to nie jest „brak tekstu”
    #[serde(skip)]
    pub unanswered: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct TrackIn {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub duration_sec: Option<f64>,
}

impl TrackIn {
    pub(crate) fn duration(&self) -> Option<f64> {
        self.duration_sec.filter(|d| d.is_finite() && *d > 0.0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Provider {
    Musixmatch,
    Lrclib,
    LyricsPlus,
    Boidu,
    YouTubeMusic,
    Unison,
    Netease,
    QqMusic,
    Kugou,
    Genius,
    LyricsOvh,
}

impl Provider {
    pub(crate) const ALL: [Provider; 11] = [
        Provider::Musixmatch,
        Provider::Lrclib,
        Provider::LyricsPlus,
        Provider::Boidu,
        Provider::YouTubeMusic,
        Provider::Unison,
        Provider::Netease,
        Provider::QqMusic,
        Provider::Kugou,
        Provider::Genius,
        Provider::LyricsOvh,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Provider::Musixmatch => "Musixmatch",
            Provider::Lrclib => "LRCLib",
            Provider::LyricsPlus => "LyricsPlus",
            Provider::Boidu => "Boidu",
            Provider::YouTubeMusic => "YouTube Music",
            Provider::Unison => "Unison",
            Provider::Netease => "Netease",
            Provider::QqMusic => "QQ Music",
            Provider::Kugou => "Kugou",
            Provider::Genius => "LyricsGenius",
            Provider::LyricsOvh => "Lyrics.ovh",
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Provider> {
        Provider::ALL.into_iter().find(|p| p.name() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lang {
    pub code: &'static str,
    locale: &'static str,
    pub hl: &'static str,
    pub gl: &'static str,
}

const fn lang(
    code: &'static str,
    locale: &'static str,
    hl: &'static str,
    gl: &'static str,
) -> Lang {
    Lang {
        code,
        locale,
        hl,
        gl,
    }
}

// zh-CN ma Singapur, bo na gl=CN YouTube Music odpowiada błędem 400
const LANGS: [Lang; 28] = [
    lang("en", "en-GB", "en", "US"),
    lang("pl", "pl-PL", "pl", "PL"),
    lang("de", "de-DE", "de", "DE"),
    lang("es", "es-ES", "es", "ES"),
    lang("fr", "fr-FR", "fr", "FR"),
    lang("pt-BR", "pt-BR", "pt", "BR"),
    lang("it", "it-IT", "it", "IT"),
    lang("vi", "vi-VN", "vi", "VN"),
    lang("ko", "ko-KR", "ko", "KR"),
    lang("hi", "hi-IN", "hi", "IN"),
    lang("ja", "ja-JP", "ja", "JP"),
    lang("zh-CN", "zh-CN", "zh-CN", "SG"),
    lang("zh-TW", "zh-TW", "zh-TW", "TW"),
    lang("ru", "ru-RU", "ru", "RU"),
    lang("uk", "uk-UA", "uk", "UA"),
    lang("tr", "tr-TR", "tr", "TR"),
    lang("id", "id-ID", "id", "ID"),
    lang("th", "th-TH", "th", "TH"),
    lang("ar", "ar-EG", "ar", "EG"),
    lang("nl", "nl-NL", "nl", "NL"),
    lang("cs", "cs-CZ", "cs", "CZ"),
    lang("hu", "hu-HU", "hu", "HU"),
    lang("ro", "ro-RO", "ro", "RO"),
    lang("sv", "sv-SE", "sv", "SE"),
    lang("el", "el-GR", "el", "GR"),
    lang("da", "da-DK", "da", "DK"),
    lang("nb", "nb-NO", "no", "NO"),
    lang("fi", "fi-FI", "fi", "FI"),
];

impl Lang {
    pub(crate) fn of(code: &str) -> Lang {
        LANGS
            .into_iter()
            .find(|l| l.code == code)
            .unwrap_or(LANGS[0])
    }

    pub(crate) fn accept_language(&self) -> String {
        if self.hl == "en" {
            "en-US,en;q=0.9".into()
        } else {
            format!("{},{};q=0.9,en-US;q=0.8,en;q=0.7", self.locale, self.hl)
        }
    }
}

// długości w UTF-16 jak String.length w 4.x, bo na nich stoją progi dopasowania
pub(crate) fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

pub(crate) fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// `Number(x)` z JS: brak pola to NaN, a null to zero.
pub(crate) fn js_num(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => js_num_str(s),
        Some(_) => f64::NAN,
    }
}

pub(crate) fn js_num_str(s: &str) -> f64 {
    let t = s.trim();
    if t.is_empty() {
        return 0.0;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// `String(x)` z JS dla wartości z JSON-a.
pub(crate) fn js_string(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => i.to_string(),
            (_, Some(u), _) => u.to_string(),
            (_, _, Some(f)) => f.to_string(),
            _ => n.to_string(),
        },
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| match x {
                Value::Null => String::new(),
                x => js_string(Some(x)),
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}

/// `String(x ?? '')`: brak pola i null dają pusty tekst.
pub(crate) fn js_text(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        v => js_string(v),
    }
}

/// `String(a || b || '')`: pierwsza prawdziwa wartość jako tekst.
pub(crate) fn js_or_str(vals: &[Option<&Value>]) -> String {
    vals.iter()
        .find(|v| truthy(**v))
        .map(|v| js_string(*v))
        .unwrap_or_default()
}

pub(crate) fn str_of(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str)
}

/// `encodeURIComponent` z JS.
pub(crate) fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub(crate) fn round_str(x: f64) -> String {
    format!("{}", x.round() as i64)
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Wszystko, czego dostawcy potrzebują poza samym utworem.
pub(crate) struct Ctx {
    pub http: http::Http,
    pub lang: Lang,
    pub smart: bool,
    pub cookie: String,
    pub client_version: String,
    pub api_key: String,
    pub mxm: Arc<musixmatch::Mxm>,
}

#[cfg(test)]
impl Ctx {
    pub(crate) fn test(http: http::Http) -> Ctx {
        Ctx {
            http,
            lang: Lang::of("en"),
            smart: true,
            cookie: String::new(),
            client_version: "1.20260101.01.00".into(),
            api_key: "test-key".into(),
            mxm: Arc::new(musixmatch::Mxm::new(None)),
        }
    }
}

fn source_query(ctx: &Ctx, track: &TrackIn) -> sources::Query {
    sources::Query {
        title: matching::search_title(&track.title, &track.artist, ctx.smart),
        artist: matching::search_artist(&track.artist, ctx.smart),
        duration: track.duration(),
        video_id: re!(r"^[A-Za-z0-9_-]{11}$")
            .is_match(&track.id)
            .then(|| track.id.clone()),
    }
}

pub(crate) async fn provider_lyrics(
    ctx: &Ctx,
    track: &TrackIn,
    p: Provider,
) -> Result<Option<LyricsResult>, String> {
    let q = source_query(ctx, track);
    let http = &ctx.http;
    let hit = match p {
        // plik z dysku nie ma filmu, a jego id przeszłoby sprawdzenie 11 znaków
        Provider::YouTubeMusic if crate::local_files::is_local_id(&track.id) => return Ok(None),
        Provider::YouTubeMusic => return youtube::ytm_lyrics(ctx, &track.id).await,
        Provider::Lrclib => return sources::lrclib(http, &q).await,
        Provider::LyricsOvh => return sources::lyrics_ovh(http, &q).await,
        Provider::Genius => return sources::genius(http, &q).await,
        Provider::Musixmatch => return musixmatch_lyrics(ctx, track).await,
        Provider::LyricsPlus => sources::lyrics_plus(http, &q).await?,
        Provider::Boidu => sources::boidu(http, &q).await?,
        Provider::Unison => sources::unison(http, &q).await?,
        Provider::Netease => sources::netease(http, &q).await?,
        Provider::QqMusic => sources::qq_music(http, &q).await?,
        Provider::Kugou => sources::kugou(http, &q).await?,
    };
    Ok(sources::source_result(p.name(), hit))
}

async fn musixmatch_lyrics(ctx: &Ctx, track: &TrackIn) -> Result<Option<LyricsResult>, String> {
    let q = musixmatch::MxmQuery {
        title: matching::search_title(&track.title, &track.artist, ctx.smart),
        artist: matching::credit_artist(&track.artist),
        duration: track.duration(),
    };
    let res = ctx
        .mxm
        .lyrics(ctx.http.clone(), q)
        .await
        .map_err(|e| e.message().to_string())?;
    let mut out = LyricsResult {
        provider: "Musixmatch".into(),
        match_score: Some(res.score),
        via: Some(res.source),
        ..Default::default()
    };
    match res.synced.filter(|s| !s.is_empty()) {
        Some(lines) => out.synced = Some(lines),
        None => out.text = res.text,
    }
    Ok(Some(out))
}

#[derive(Deserialize, Default)]
pub struct Prefs {
    #[serde(default)]
    order: Vec<String>,
    #[serde(default)]
    off: Vec<String>,
}

/// Kolejność źródeł, dopóki użytkownik jej nie zmieni.
const DEFAULT_ORDER: [&str; 11] = [
    "Musixmatch",
    "LRCLib",
    "LyricsPlus",
    "Boidu",
    "YouTube Music",
    "Unison",
    "Netease",
    "QQ Music",
    "Kugou",
    "LyricsGenius",
    "Lyrics.ovh",
];

impl Prefs {
    /// Znane źródła bez powtórzeń, brakujące wchodzą na swoje domyślne miejsce.
    pub fn normalized(raw: Option<&str>) -> Prefs {
        let data: Prefs = raw
            .and_then(|r| serde_json::from_str(r).ok())
            .unwrap_or_default();
        let known = |v: Vec<String>| {
            let mut out: Vec<String> = Vec::new();
            for x in v {
                if DEFAULT_ORDER.contains(&x.as_str()) && !out.contains(&x) {
                    out.push(x);
                }
            }
            out
        };
        let mut order = known(data.order);
        for (i, id) in DEFAULT_ORDER.iter().enumerate() {
            if !order.iter().any(|o| o == id) {
                order.insert(i.min(order.len()), id.to_string());
            }
        }
        Prefs {
            order,
            off: known(data.off),
        }
    }
}

fn providers(names: &[String]) -> Vec<Provider> {
    let mut out = Vec::new();
    for p in names.iter().filter_map(|n| Provider::parse(n)) {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

struct Cached {
    key: String,
    data: LyricsResult,
    at: u64,
    ok: bool,
}

static CACHE: Mutex<Vec<Cached>> = Mutex::new(Vec::new());
const CACHE_LIMIT: usize = 20;
const OK_TTL_MS: u64 = 20 * 60 * 1000;
const FAIL_TTL_MS: u64 = 2 * 60 * 1000;

fn cache() -> std::sync::MutexGuard<'static, Vec<Cached>> {
    CACHE.lock().unwrap_or_else(|e| e.into_inner())
}

fn cache_get(key: &str) -> Option<LyricsResult> {
    let now = now_ms();
    cache()
        .iter()
        .find(|c| c.key == key)
        .filter(|c| now.saturating_sub(c.at) < if c.ok { OK_TTL_MS } else { FAIL_TTL_MS })
        .map(|c| c.data.clone())
}

fn cache_put(key: String, data: LyricsResult) {
    let entry = Cached {
        ok: data.has_synced() || data.has_text(),
        key,
        data,
        at: now_ms(),
    };
    let mut c = cache();
    match c.iter_mut().find(|c| c.key == entry.key) {
        Some(old) => *old = entry,
        None => c.push(entry),
    }
    let extra = c.len().saturating_sub(CACHE_LIMIT);
    c.drain(..extra);
}

static MXM: OnceLock<Arc<musixmatch::Mxm>> = OnceLock::new();

/// Tekst utworu ze źródłami i ustawieniami użytkownika.
pub use reasons::reason_text;

/// Wczesny wynik (zweryfikowany zwykły tekst) i lepsze źródło, zanim przyjdzie odpowiedź końcowa.
pub type OnUpdate = Arc<dyn Fn(LyricsResult) + Send + Sync>;

/// Bez „słowo po słowie” wiersz wypełnia się równo, ale dalej tylko od wejścia do końca śpiewu.
fn even(words: &mut Vec<(f64, usize)>) {
    if words.len() > 2 {
        words.drain(1..words.len() - 1);
    }
}

/// Poprawiony tytuł i wykonawca utworu z `zenith_lyrics_fixes`.
pub fn fixed_names(id: &str) -> (Option<String>, Option<String>) {
    let all: Vec<Value> = crate::prefs::value("zenith_lyrics_fixes")
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let fix = all
        .iter()
        .find(|e| e[0].as_str() == Some(id))
        .map(|e| &e[1]);
    let get = |k: &str| fix.and_then(|f| f[k].as_str()).map(str::to_string);
    (get("title"), get("artist"))
}

/// Kolejność źródeł z ustawień (pierwsze to „główne źródło”, też wyłączone) i same włączone.
pub fn source_order() -> (Vec<String>, Vec<String>) {
    let p = Prefs::normalized(crate::prefs::value("zenith_lyrics_sources").as_deref());
    let on = p
        .order
        .iter()
        .filter(|x| !p.off.contains(x))
        .cloned()
        .collect();
    (p.order, on)
}

pub async fn lyrics_native(
    track: serde_json::Value,
    preferred: Option<String>,
    on_update: Option<OnUpdate>,
) -> Result<LyricsResult, String> {
    // po tytule odcinka źródła znalazłyby co najwyżej przypadkową piosenkę
    if !track["show"].is_null() {
        return Ok(LyricsResult {
            provider: "Auto".into(),
            ..Default::default()
        });
    }
    let text = |k: &str| track[k].as_str().unwrap_or_default().to_string();
    let (title, artist) = fixed_names(&text("id"));
    let track_in = TrackIn {
        id: text("id"),
        title: title.unwrap_or_else(|| text("title")),
        artist: artist.unwrap_or_else(|| text("artist")),
        // długość z odtwarzacza, gdy kolejka jej nie zna
        duration_sec: track["durationSec"]
            .as_f64()
            .or(track["duration"].as_f64())
            .or_else(|| crate::native_audio::snapshot().d.filter(|d| *d > 0.0)),
    };
    // brak wpisu to wartość domyślna, inaczej „1” znaczy włączone
    let flag = |k: &str, fallback: bool| crate::prefs::value(k).map_or(fallback, |v| v == "1");
    let opts = Opts {
        lang: crate::innertube::native_lang(),
        preferred,
        prefs: Prefs::normalized(crate::prefs::value("zenith_lyrics_sources").as_deref()),
        smart: crate::prefs::plugin_flag("smart-lyrics").unwrap_or(true),
        upgrade: flag("zenith_lyrics_upgrade", true),
        words: flag(WORDS, false),
    };
    let cookie = if crate::innertube::native_signed_in() {
        crate::ytm_api::resolve_cookies_public()
    } else {
        String::new()
    };
    fetch(track_in, opts, cookie, on_update).await
}

/// Tekst do tagu pliku: LRC, gdy są czasy, inaczej zwykły tekst.
pub(crate) fn embeddable(r: &LyricsResult) -> Option<String> {
    let text = match r.synced.as_deref() {
        Some(lines) if !lines.is_empty() => parse::as_lrc(lines),
        _ => r.text.clone()?,
    };
    Some(text).filter(|t| !t.trim().is_empty())
}

/// Przełącznik „Słowo po słowie”; bez niego każda linia wypełnia się równo.
pub const WORDS: &str = "zenith_lyrics_words";

pub(crate) struct Opts {
    lang: String,
    preferred: Option<String>,
    prefs: Prefs,
    smart: bool,
    upgrade: bool,
    words: bool,
}

/// Tekst pobierany przez Rust jako gość (pilot bez okna, plik do pobrania) ze źródłami, które podało okno.
pub(crate) async fn as_guest(track: TrackIn, cfg: &serde_json::Value) -> Option<LyricsResult> {
    // brak ustawień: starsze okno, wyłączony pilot albo tekst w pobranych plikach jest wyłączony
    if !cfg.is_object() {
        return None;
    }
    let opts = Opts {
        lang: cfg["lang"].as_str().unwrap_or("en").to_string(),
        preferred: None,
        // stary zapis bez nowszych źródeł albo brak wpisu dostają kolejność domyślną jak w oknie
        prefs: Prefs::normalized(Some(&cfg["prefs"].to_string())),
        smart: cfg["smart"].as_bool().unwrap_or(true),
        upgrade: false,
        words: false,
    };
    fetch(track, opts, String::new(), None).await.ok()
}

async fn fetch(
    track: TrackIn,
    o: Opts,
    cookie: String,
    notify: Option<auto::Notify>,
) -> Result<LyricsResult, String> {
    let Opts {
        lang,
        preferred,
        prefs,
        smart,
        upgrade,
        words,
    } = o;
    let own = own_file::find(track.id.clone()).await;
    let has_own = own.is_some();
    let marked = move |mut r: LyricsResult| {
        r.own_file = has_own;
        if !words {
            for l in r.synced.iter_mut().flatten() {
                [&mut l.words, &mut l.bg_words]
                    .into_iter()
                    .flatten()
                    .for_each(even);
            }
        }
        r
    };
    let preferred = preferred
        .filter(|p| !p.is_empty() && p != own_file::FILE || has_own)
        .unwrap_or_else(|| "Auto".into());
    let auto = preferred == "Auto";
    match &own {
        // własny tekst wygrywa także bez czasów, bo ktoś napisał go do tego utworu
        Some(o) if auto && o.lyrics.provider == studio::MINE => {
            return Ok(marked(o.lyrics.clone()));
        }
        Some(o) if preferred == own_file::FILE || auto && o.mine && o.lyrics.has_synced() => {
            return Ok(marked(o.lyrics.clone()));
        }
        _ => {}
    }
    // tekst z pliku bez czasów i ten z pobranego utworu czekają, aż sieć nie ma nic lepszego
    let pick = |net: LyricsResult| match &own {
        Some(o) if auto && !net.has_synced() && (o.mine || !net.has_text()) => {
            marked(o.lyrics.clone())
        }
        _ => marked(net),
    };
    let order = providers(&prefs.order);
    let off = providers(&prefs.off);
    let enabled: Vec<Provider> = order.iter().copied().filter(|p| !off.contains(p)).collect();
    let names: Vec<&str> = enabled.iter().map(|p| p.name()).collect();
    // zmiana źródeł albo podmian musi pobrać tekst od nowa
    let key = format!(
        "{}:{preferred}:{lang}:{}:{}:{}{}",
        track.id,
        u8::from(smart),
        names.join(","),
        u8::from(upgrade),
        u8::from(words)
    );
    if let Some(hit) = cache_get(&key) {
        return Ok(pick(hit));
    }
    let http = http::Http::net().ok_or("HTTP client unavailable")?;
    crate::ytm_api::hydrate_innertube();
    let cfg = crate::ytm_api::current_innertube();
    let mxm = MXM
        .get_or_init(|| {
            let dir = crate::host::data_dir().ok();
            if let Some(d) = &dir {
                let _ = std::fs::create_dir_all(d);
            }
            Arc::new(musixmatch::Mxm::new(dir.map(|d| d.join("musixmatch.bin"))))
        })
        .clone();
    let ctx = Arc::new(Ctx {
        http,
        lang: Lang::of(&lang),
        smart,
        cookie,
        client_version: cfg.client_version,
        api_key: cfg.api_key,
        mxm,
    });
    let track = Arc::new(track);
    let native = [&track.title, &track.artist]
        .into_iter()
        .any(|t| matching::other_script(t));
    let fetch: auto::Fetch = Arc::new(move |p| {
        let (ctx, track) = (ctx.clone(), track.clone());
        async move { provider_lyrics(&ctx, &track, p).await }.boxed()
    });
    let req = auto::Request {
        preferred,
        enabled,
        order,
        upgrade,
        words,
        native,
    };
    let notify = notify.map(|n| -> auto::Notify { Arc::new(move |r| n(marked(r))) });
    let result = auto::get_lyrics(fetch, notify, req).await;
    if !result.unreachable {
        cache_put(key, result.clone());
    }
    Ok(pick(result))
}

pub fn lyrics_clear_cache() {
    cache().clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_forgotten_pattern_is_built_again() {
        static P: Pattern = Pattern::new("^a+$");
        let one = P.get();
        assert!(Arc::ptr_eq(&one, &P.get()));
        forget();
        let two = P.get();
        assert!(!Arc::ptr_eq(&one, &two) && one.is_match("aa") && two.is_match("aa"));
    }

    #[test]
    fn missing_prefs_get_the_default_order_like_the_web() {
        assert_eq!(Prefs::normalized(None).order, DEFAULT_ORDER);
        let p = Prefs::normalized(Some(
            r#"{"order":["Kugou","LRCLib","Kugou","Nope"],"off":["Boidu","x"]}"#,
        ));
        assert_eq!(&p.order[..3], ["Musixmatch", "Kugou", "LyricsPlus"]);
        assert_eq!(p.order.len(), DEFAULT_ORDER.len());
        assert_eq!(p.off, ["Boidu"]);
    }

    #[test]
    fn even_fill_keeps_when_singing_starts_and_ends() {
        let mut words = vec![(0.0, 0), (0.6, 5), (0.6, 6), (1.4, 11)];
        even(&mut words);
        assert_eq!(words, [(0.0, 0), (1.4, 11)]);
        even(&mut words);
        assert_eq!(words.len(), 2);
    }

    #[test]
    fn cache_keeps_the_newest_twenty_and_drops_unknown_sources() {
        lyrics_clear_cache();
        for i in 0..21 {
            cache_put(
                format!("k{i}"),
                LyricsResult::plain("LRCLib", "x".into(), None),
            );
        }
        assert!(cache_get("k0").is_none());
        assert!(cache_get("k20").is_some());
        cache_put("k1".into(), LyricsResult::default());
        assert_eq!(cache()[0].key, "k1");
        lyrics_clear_cache();
        let names = ["Boidu", "Nope", "Boidu", "LRCLib"].map(String::from);
        assert_eq!(providers(&names), [Provider::Boidu, Provider::Lrclib]);
    }
}
