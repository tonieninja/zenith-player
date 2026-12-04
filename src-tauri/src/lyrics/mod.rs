#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use serde_json::Value;

macro_rules! re {
    ($s:expr) => {{
        static R: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new($s).unwrap());
        &*R
    }};
}

mod http;
mod matching;
mod musixmatch;
mod parse;
mod sources;
mod youtube;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Line {
    pub time: f64,
    pub text: String,
}

pub(crate) fn line(time: f64, text: &str) -> Line {
    Line {
        time,
        text: text.to_string(),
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

const LANGS: [Lang; 7] = [
    Lang {
        code: "en",
        locale: "en-GB",
        hl: "en",
        gl: "US",
    },
    Lang {
        code: "pl",
        locale: "pl-PL",
        hl: "pl",
        gl: "PL",
    },
    Lang {
        code: "de",
        locale: "de-DE",
        hl: "de",
        gl: "DE",
    },
    Lang {
        code: "es",
        locale: "es-ES",
        hl: "es",
        gl: "ES",
    },
    Lang {
        code: "fr",
        locale: "fr-FR",
        hl: "fr",
        gl: "FR",
    },
    Lang {
        code: "pt-BR",
        locale: "pt-BR",
        hl: "pt",
        gl: "BR",
    },
    Lang {
        code: "it",
        locale: "it-IT",
        hl: "it",
        gl: "IT",
    },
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

// długości liczymy jak String.length w JS, bo na nich stoją progi przeniesione z frontendu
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
    pub mxm: std::sync::Arc<musixmatch::Mxm>,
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
            mxm: std::sync::Arc::new(musixmatch::Mxm::new(None)),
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
