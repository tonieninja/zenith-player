//! Strumienie SABR: część klientów nie dostaje już adresów plików, tylko jeden adres oddający kawałki o podanym czasie.
//! Każdy kawałek niesie swoje miejsce w pliku, więc silnik i pobieranie widzą zwykły plik z zakresami.
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{header, StatusCode};
use axum::response::Response;
use base64::Engine;
use futures_util::Stream;
use serde_json::Value;

use crate::cast::{get_varint, put_varint};
use crate::stream_proxy::{allowed_upstream, parse_range, preferred_client};

// reszta jest po stronie Zenitha, więc siedzi za krzyżykiem i nie wychodzi do sieci
const MARK: &str = "#sabr&";
const MAX_REPLY: usize = 16 << 20;

pub fn is(url: &str) -> bool {
    url.contains(MARK)
}

pub fn param(url: &str, key: &str) -> Option<String> {
    let (_, own) = url.split_once(MARK)?;
    let mut all = url::form_urlencoded::parse(own.as_bytes());
    all.find(|(k, _)| k == key).map(|(_, v)| v.into_owned())
}

/// Adres dla każdego dźwięku, który YouTube podał bez własnego; wybór między nimi zostaje zwykły.
pub fn fill(data: &mut Value, client_id: i32, signed: bool) {
    let text = |p: &str| data.pointer(p).and_then(Value::as_str).map(str::to_string);
    let config =
        "/playerConfig/mediaCommonConfig/mediaUstreamerRequestConfig/videoPlaybackUstreamerConfig";
    let (Some(base), Some(config)) = (text("/streamingData/serverAbrStreamingUrl"), text(config))
    else {
        return;
    };
    let visitor = text("/responseContext/visitorData").unwrap_or_default();
    let video = text("/videoDetails/videoId").unwrap_or_default();
    let Some(all) = data
        .pointer_mut("/streamingData/adaptiveFormats")
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    for f in all {
        let of = |k: &str| match &f[k] {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        let mime = of("mimeType");
        let mime = mime.split(';').next().unwrap_or("");
        let has_own = f.get("url").is_some() || f.get("signatureCipher").is_some();
        if has_own || !mime.starts_with("audio/") {
            continue;
        }
        let secs = of("approxDurationMs").parse::<f64>().unwrap_or(0.0) / 1000.0;
        let own = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("itag", &of("itag"))
            .append_pair("lmt", &of("lastModified"))
            .append_pair("xtags", &of("xtags"))
            .append_pair("clen", &of("contentLength"))
            .append_pair("dur", &secs.to_string())
            .append_pair("mime", mime)
            .append_pair("cid", &client_id.to_string())
            .append_pair("vd", &visitor)
            .append_pair("vid", &video)
            // sam znak, że to konto: adres trafia na dysk, więc nie ma w nim identyfikatora
            .append_pair("me", if signed { "1" } else { "" })
            .append_pair("cfg", &config)
            .finish();
        f["url"] = Value::String(format!("{base}{MARK}{own}"));
    }
}

fn num(out: &mut Vec<u8>, field: u64, v: u64) {
    put_varint(out, field << 3);
    put_varint(out, v);
}

fn blob(out: &mut Vec<u8>, field: u64, b: &[u8]) {
    put_varint(out, field << 3 | 2);
    put_varint(out, b.len() as u64);
    out.extend_from_slice(b);
}

enum Field<'a> {
    Num(u64),
    Blob(&'a [u8]),
}

/// Pola wiadomości protobuf; None przy uciętej.
fn fields(b: &[u8]) -> Option<HashMap<u64, Field<'_>>> {
    let (mut i, mut out) = (0, HashMap::new());
    while i < b.len() {
        let key = get_varint(b, &mut i)?;
        let n = match key & 7 {
            0 => {
                out.insert(key >> 3, Field::Num(get_varint(b, &mut i)?));
                continue;
            }
            1 => 8,
            2 => usize::try_from(get_varint(b, &mut i)?).ok()?,
            5 => 4,
            _ => return None,
        };
        let end = i.checked_add(n)?;
        out.insert(key >> 3, Field::Blob(b.get(i..end)?));
        i = end;
    }
    Some(out)
}

fn n(f: &HashMap<u64, Field>, k: u64) -> u64 {
    match f.get(&k) {
        Some(Field::Num(v)) => *v,
        _ => 0,
    }
}

fn b<'a>(f: &HashMap<u64, Field<'a>>, k: u64) -> &'a [u8] {
    match f.get(&k) {
        Some(Field::Blob(v)) => v,
        _ => &[],
    }
}

/// Liczba z nagłówka UMP: ile bajtów zajmuje, mówią najstarsze bity pierwszego.
fn size(b: &[u8], i: &mut usize) -> Option<usize> {
    let first = *b.get(*i)? as usize;
    let more = (first as u8).leading_ones().min(4) as usize;
    let rest = b.get(*i + 1..*i + 1 + more)?;
    *i += 1 + more;
    let high = rest.iter().rev().fold(0usize, |v, x| v << 8 | *x as usize);
    Some(match more {
        4 => high,
        _ => high << (7 - more) | first & (0x7f >> more),
    })
}

#[derive(Clone, Debug)]
struct Piece {
    /// Miejsce w pliku.
    at: u64,
    /// Początek i długość w ms; nagłówek pliku nie ma żadnego.
    begin: u64,
    ms: u64,
    head: bool,
    data: Bytes,
}

impl Piece {
    fn end(&self) -> u64 {
        self.at + self.data.len() as u64
    }

    fn holds(&self, at: u64) -> bool {
        (self.at..self.end()).contains(&at)
    }
}

#[derive(Default)]
struct Reply {
    pieces: Vec<Piece>,
    cookie: Vec<u8>,
    contexts: Vec<(u64, Vec<u8>)>,
    redirect: Option<String>,
    error: Option<String>,
    /// 1 to zgoda, 2 to minuta na próbę, 3 to odmowa bez tokenu PO.
    guard: u64,
    wait: u64,
}

fn read(raw: &[u8], itag: u64) -> Option<Reply> {
    let mut out = Reply::default();
    let mut open: HashMap<usize, (Piece, u64, Vec<u8>)> = HashMap::new();
    let mut i = 0;
    while i < raw.len() {
        let kind = size(raw, &mut i)?;
        let len = size(raw, &mut i)?;
        let part = raw.get(i..i.checked_add(len)?)?;
        i += len;
        match kind {
            20 => {
                let f = fields(part)?;
                let piece = Piece {
                    at: n(&f, 6),
                    begin: n(&f, 11),
                    ms: n(&f, 12),
                    head: n(&f, 8) == 1,
                    data: Bytes::new(),
                };
                // spakowanych kawałków ani innej ścieżki nikt tu nie zamawiał
                if n(&f, 3) == itag && n(&f, 7) == 0 {
                    open.insert(n(&f, 1) as usize, (piece, n(&f, 14), Vec::new()));
                }
            }
            21 => {
                let mut at = 0;
                let id = size(part, &mut at)?;
                if let Some((_, _, data)) = open.get_mut(&id) {
                    data.extend_from_slice(&part[at..]);
                }
            }
            22 => {
                if let Some((mut p, want, data)) = open.remove(&size(part, &mut 0)?) {
                    if !data.is_empty() && (want == 0 || want == data.len() as u64) {
                        p.data = data.into();
                        out.pieces.push(p);
                    }
                }
            }
            35 => {
                let f = fields(part)?;
                out.wait = n(&f, 4);
                out.cookie = b(&f, 7).to_vec();
            }
            43 => out.redirect = String::from_utf8(b(&fields(part)?, 1).to_vec()).ok(),
            44 => {
                let f = fields(part)?;
                let why = String::from_utf8_lossy(b(&f, 1)).into_owned();
                out.error = Some(format!("{why} {}", n(&f, 2)));
            }
            46 => out.error = Some("reload".into()),
            57 => {
                let f = fields(part)?;
                out.contexts.push((n(&f, 1), b(&f, 3).to_vec()));
            }
            58 => out.guard = n(&fields(part)?, 1),
            _ => {}
        }
    }
    Some(out)
}

struct Talk {
    base: String,
    token: Vec<u8>,
    cookie: Vec<u8>,
    contexts: BTreeMap<u64, Vec<u8>>,
    asked: u32,
    /// Ostatnia odpowiedź: zwykle dwa kawałki, ok. 330 KB.
    kept: Vec<Piece>,
}

pub struct Song {
    ua: String,
    itag: u64,
    format: Vec<u8>,
    config: Vec<u8>,
    client: Vec<u8>,
    mime: String,
    visitor: String,
    video: String,
    signed: bool,
    total: u64,
    ms: u64,
    head: Piece,
    talk: Mutex<Talk>,
}

type Opened = VecDeque<(String, Arc<Song>)>;

// grany, następny i jeden pobierany
const MAX_OPEN: usize = 3;

fn opened() -> MutexGuard<'static, Opened> {
    static OPENED: Mutex<Opened> = Mutex::new(VecDeque::new());
    OPENED.lock().unwrap_or_else(|p| p.into_inner())
}

fn bytes_of(text: &str) -> Option<Vec<u8>> {
    let plain = text
        .trim_end_matches('=')
        .replace('-', "+")
        .replace('_', "/");
    let engine = base64::engine::general_purpose::STANDARD_NO_PAD;
    engine.decode(plain).ok()
}

pub async fn open(url: &str, ua: &str) -> Option<Arc<Song>> {
    let known = opened()
        .iter()
        .find(|(u, _)| u == url)
        .map(|(_, s)| s.clone());
    if known.is_some() {
        return known;
    }
    let mut song = Song::new(url, ua)?;
    let song = match song.start().await {
        Ok(()) => Arc::new(song),
        Err(e) => {
            crate::diag::log(format!("[sabr] {e}"));
            return None;
        }
    };
    let mut all = opened();
    all.push_back((url.to_string(), song.clone()));
    if all.len() > MAX_OPEN {
        all.pop_front();
    }
    Some(song)
}

impl Song {
    fn new(url: &str, ua: &str) -> Option<Self> {
        let (base, _) = url.split_once(MARK).filter(|(b, _)| allowed_upstream(b))?;
        let int = |k: &str| param(url, k)?.parse::<u64>().ok();
        let itag = int("itag")?;
        let mut format = Vec::new();
        num(&mut format, 1, itag);
        num(&mut format, 2, int("lmt")?);
        if let Some(x) = param(url, "xtags").filter(|x| !x.is_empty()) {
            blob(&mut format, 3, x.as_bytes());
        }
        let mut client = Vec::new();
        num(&mut client, 16, int("cid")?);
        if let Some(v) = crate::player::query_param(base, "cver") {
            blob(&mut client, 17, v.as_bytes());
        }
        Some(Song {
            ua: ua.to_string(),
            itag,
            format,
            config: bytes_of(&param(url, "cfg")?)?,
            client,
            mime: param(url, "mime")?,
            visitor: param(url, "vd").unwrap_or_default(),
            video: param(url, "vid").unwrap_or_default(),
            signed: param(url, "me").as_deref() == Some("1"),
            total: int("clen").filter(|n| *n > 0)?,
            ms: (param(url, "dur")?.parse::<f64>().ok()? * 1000.0) as u64,
            head: Piece {
                at: 0,
                begin: 0,
                ms: 0,
                head: true,
                data: Bytes::new(),
            },
            talk: Mutex::new(Talk {
                base: base.to_string(),
                token: Vec::new(),
                cookie: Vec::new(),
                contexts: BTreeMap::new(),
                asked: 0,
                kept: Vec::new(),
            }),
        })
    }

    fn talk(&self) -> MutexGuard<'_, Talk> {
        self.talk.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn request(&self, at: u64, first: bool) -> (String, Vec<u8>) {
        let mut t = self.talk();
        t.asked += 1;
        let mut state = Vec::new();
        num(&mut state, 28, at);
        num(&mut state, 34, 1);
        // tylko dźwięk
        num(&mut state, 40, 1);
        let mut who = Vec::new();
        blob(&mut who, 1, &self.client);
        for (field, v) in [(2, &t.token), (3, &t.cookie)] {
            if !v.is_empty() {
                blob(&mut who, field, v);
            }
        }
        for (kind, v) in &t.contexts {
            let mut c = Vec::new();
            num(&mut c, 1, *kind);
            blob(&mut c, 2, v);
            blob(&mut who, 5, &c);
        }
        let mut out = Vec::new();
        blob(&mut out, 1, &state);
        // format, który już znamy, przychodzi bez nagłówka pliku
        if !first {
            blob(&mut out, 2, &self.format);
        }
        blob(&mut out, 5, &self.config);
        blob(&mut out, 16, &self.format);
        blob(&mut out, 19, &who);
        (format!("{}&rn={}", t.base, t.asked), out)
    }

    async fn ask(&self, at: u64, first: bool) -> Result<Reply, String> {
        for _ in 0..4 {
            let (url, body) = self.request(at, first);
            let http = preferred_client().ok_or("no http client")?;
            let r = http
                .post(url)
                .header(header::USER_AGENT, &self.ua)
                .header(header::CONTENT_TYPE, "application/x-protobuf")
                .timeout(Duration::from_secs(30))
                .body(body)
                .send()
                .await
                .map_err(|e| e.without_url().to_string())?;
            crate::pace::count(r.status().as_u16());
            if !r.status().is_success() {
                return Err(format!("HTTP {}", r.status().as_u16()));
            }
            let raw = crate::rules::body(r, MAX_REPLY).await?;
            let mut got = read(&raw, self.itag).ok_or("unreadable answer")?;
            {
                let mut t = self.talk();
                if !got.cookie.is_empty() {
                    t.cookie = std::mem::take(&mut got.cookie);
                }
                t.contexts.extend(std::mem::take(&mut got.contexts));
            }
            if let Some(e) = got.error {
                return Err(e);
            }
            if let Some(to) = got.redirect.take() {
                if !allowed_upstream(&to) {
                    return Err("strange redirect".into());
                }
                self.talk().base = to;
            }
            // odmowa się nie cofa, a każda powtórka to 3 s ciszy
            if !got.pieces.is_empty() || got.guard > 1 {
                return Ok(got);
            }
            tokio::time::sleep(Duration::from_millis(got.wait.min(3000))).await;
        }
        Err("no data".into())
    }

    /// Nagłówek pliku i pierwsze kawałki; przy zgodzie tylko na próbę dochodzi token PO i sprawdzenie dalszej części.
    async fn start(&mut self) -> Result<(), String> {
        let mut got = self.ask(0, true).await?;
        if got.guard > 1 {
            let account = match self.signed {
                true => crate::stream::account_id().await,
                false => None,
            };
            let session = account.unwrap_or_else(|| self.visitor.clone());
            let token = crate::potoken::mint(crate::potoken::owner(&self.video, &session)).await;
            self.talk().token = token
                .as_deref()
                .and_then(bytes_of)
                .ok_or("needs a po token")?;
            got = self.ask(0, true).await?;
            if self.ask(self.ms * 6 / 10, false).await?.guard > 1 {
                crate::potoken::refused(&session);
                return Err("po token refused".into());
            }
        }
        let (head, rest) = got.pieces.into_iter().partition::<Vec<_>, _>(|p| p.head);
        self.head = head
            .into_iter()
            .find(|p| p.at == 0)
            .ok_or("no file header")?;
        self.talk().kept = rest;
        Ok(())
    }

    /// Od którego czasu prosić o bajt `at`: zna go koniec poprzedniego kawałka, a po skoku tylko proporcja.
    fn time_of(&self, at: u64) -> u64 {
        if let Some(p) = self.talk().kept.iter().find(|p| p.end() == at) {
            return p.begin + p.ms;
        }
        let from = self.head.end();
        let all = self.total.saturating_sub(from).max(1);
        (at.saturating_sub(from) as u128 * self.ms as u128 / all as u128) as u64
    }

    async fn piece(&self, at: u64) -> Result<Piece, String> {
        if self.head.holds(at) {
            return Ok(self.head.clone());
        }
        let known = self.talk().kept.iter().find(|p| p.holds(at)).cloned();
        if let Some(p) = known {
            return Ok(p);
        }
        let mut ms = self.time_of(at);
        for _ in 0..5 {
            let got = self.ask(ms, false).await?.pieces;
            let hit = got.iter().find(|p| p.holds(at)).cloned();
            let (first, last) = (got.first().cloned(), got.last().cloned());
            self.talk().kept = got;
            if let Some(p) = hit {
                return Ok(p);
            }
            ms = match (first, last) {
                (Some(p), _) if at < p.at => {
                    let back = (p.at - at) as u128 * self.ms as u128 / self.total.max(1) as u128;
                    p.begin.saturating_sub(back as u64 + 2000)
                }
                (_, Some(p)) => p.begin + p.ms,
                _ => break,
            };
        }
        Err(format!("no piece with byte {at}"))
    }

    fn stream(self: Arc<Self>, start: u64, last: u64) -> impl Stream<Item = io::Result<Bytes>> {
        futures_util::stream::try_unfold((self, start), move |(s, at)| async move {
            if at > last {
                return Ok(None);
            }
            let p = s.piece(at).await.map_err(io::Error::other)?;
            let (a, z) = (at - p.at, p.end().min(last + 1) - p.at);
            Ok(Some((p.data.slice(a as usize..z as usize), (s, p.at + z))))
        })
    }
}

/// Odpowiedź lokalnego proxy z prawdziwym rozmiarem i zakresami.
pub async fn respond(
    id: &str,
    url: &str,
    ua: &str,
    range: Option<&str>,
) -> Result<Response, StatusCode> {
    let id = id.split('/').next().unwrap_or(id);
    let Some(song) = open(url, ua).await else {
        crate::stream::evict_cached_url(id);
        return Err(StatusCode::BAD_GATEWAY);
    };
    let total = song.total;
    let want = range.and_then(parse_range);
    let (start, end) = want.unwrap_or((0, None));
    let last = end.unwrap_or(u64::MAX).min(total - 1);
    if start > last {
        return Err(StatusCode::RANGE_NOT_SATISFIABLE);
    }
    let mut b = Response::builder()
        .header(header::CONTENT_TYPE, song.mime.as_str())
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, last - start + 1);
    if want.is_some() {
        let place = format!("bytes {start}-{last}/{total}");
        b = b
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_RANGE, place);
    }
    b.body(Body::from_stream(song.stream(start, last)))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    fn part(out: &mut Vec<u8>, kind: u8, body: &[u8]) {
        out.push(kind);
        match body.len() {
            n @ 0..=127 => out.push(n as u8),
            n => out.extend([0x80 | (n & 63) as u8, (n >> 6) as u8]),
        }
        out.extend_from_slice(body);
    }

    fn head(id: u64, at: u64, first: bool, begin: u64, len: usize) -> Vec<u8> {
        let mut h = Vec::new();
        for (k, v) in [(1, id), (3, 251), (6, at), (8, first as u64), (11, begin)] {
            num(&mut h, k, v);
        }
        num(&mut h, 12, 10_000);
        num(&mut h, 14, len as u64);
        h
    }

    #[test]
    fn mixed_parts_come_back_as_pieces_of_the_file() {
        let mut raw = Vec::new();
        part(&mut raw, 20, &head(0, 0, true, 0, 3));
        part(&mut raw, 20, &head(1, 3, false, 0, 200));
        part(&mut raw, 21, &[0, 1, 2, 3]);
        part(&mut raw, 21, &[&[1][..], &[7; 150]].concat());
        part(&mut raw, 22, &[0]);
        part(&mut raw, 21, &[&[1][..], &[8; 50]].concat());
        part(&mut raw, 22, &[1]);
        part(&mut raw, 58, &[8, 2]);
        let got = read(&raw, 251).unwrap();
        assert_eq!(got.guard, 2);
        assert_eq!(got.pieces.len(), 2);
        assert!(got.pieces[0].head && got.pieces[0].data[..] == [1, 2, 3]);
        assert_eq!((got.pieces[1].at, got.pieces[1].end()), (3, 203));
        // urwana odpowiedź to błąd, a kawałek bez reszty bajtów przepada
        assert!(read(&raw[..raw.len() - 1], 251).is_none());
        let mut cut = Vec::new();
        part(&mut cut, 20, &head(1, 3, false, 0, 200));
        part(&mut cut, 21, &[1, 9]);
        part(&mut cut, 22, &[1]);
        assert!(read(&cut, 251).unwrap().pieces.is_empty());
    }

    #[test]
    fn a_broken_reply_never_panics() {
        let mut raw = Vec::new();
        part(&mut raw, 20, &head(1, 3, false, 0, 6));
        part(&mut raw, 21, &[1, 1, 2, 3, 4, 5, 6]);
        part(&mut raw, 22, &[1]);
        part(&mut raw, 35, &[0x20, 9, 0x3a, 1, 7]);
        part(&mut raw, 57, &[8, 2, 0x1a, 1, 7]);
        part(&mut raw, 43, b"\x0a\x03a:/");
        crate::mangled::bytes(&[raw], |b| drop(read(b, 251)));
    }

    #[test]
    fn sizes_take_one_to_five_bytes() {
        for (raw, want) in [
            (&[5][..], 5),
            (&[0x80 | 5, 2], 5 | 2 << 6),
            (&[0xc0 | 5, 2, 1], 5 | (2 | 1 << 8) << 5),
            (&[0xe0 | 5, 2, 1, 1], 5 | (2 | 1 << 8 | 1 << 16) << 4),
            (&[0xf0, 1, 2, 3, 0], 1 | 2 << 8 | 3 << 16),
        ] {
            let mut i = 0;
            assert_eq!(size(raw, &mut i), Some(want));
            assert_eq!(i, raw.len());
        }
        assert_eq!(size(&[0xf0, 1], &mut 0), None);
    }

    /// Adres, który chce tokenu gościa, a po innym nie przyjmuje już żadnego, tak jak YouTube.
    async fn wants_the_guest() -> (Song, Arc<AtomicU32>) {
        let (asked, spoiled) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
        let count = asked.clone();
        let app = axum::Router::new().fallback(async move |body: Bytes| {
            count.fetch_add(1, Relaxed);
            let all = fields(&body).unwrap();
            let who = fields(b(&all, 19)).unwrap();
            let (token, at) = (b(&who, 2), n(&fields(b(&all, 1)).unwrap(), 28));
            spoiled.fetch_add((!token.is_empty() && token != b"guest") as u32, Relaxed);
            let good = token == b"guest" && spoiled.load(Relaxed) == 0;
            let mut raw = Vec::new();
            part(&mut raw, 58, &[8, if good { 1 } else { 2 }]);
            part(&mut raw, 35, &[0x20, 0xb8, 0x17]);
            if good || at == 0 {
                part(&mut raw, 20, &head(1, 0, at == 0, at, 1));
                part(&mut raw, 21, &[1, 7]);
                part(&mut raw, 22, &[1]);
            }
            raw
        });
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let place = format!("http://{}/?x=1", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await });
        let own = "itag=251&lmt=1&clen=9&dur=100&mime=audio/webm&cid=67&cfg=AQID&vid=sabr-film&vd=sabr-guest";
        let song = Song::new(&format!("https://r1.googlevideo.com/v{MARK}{own}"), "ua").unwrap();
        song.talk().base = place;
        (song, asked)
    }

    #[tokio::test]
    async fn a_refused_token_gives_way_to_the_other_id_on_the_next_address() {
        let kept = [("sabr-film", "ZmlsbQ"), ("sabr-guest", "Z3Vlc3Q")];
        let run = async {
            let (mut song, asked) = wants_the_guest().await;
            let first = song.start().await;
            assert_eq!(
                (first, asked.load(Relaxed)),
                (Err("po token refused".into()), 3)
            );
            wants_the_guest().await.0.start().await
        };
        assert_eq!(crate::potoken::tests::with_tokens(&kept, run).await, Ok(()));
    }

    #[test]
    fn only_audio_without_its_own_address_gets_one() {
        let mut d = json!({
            "responseContext": { "visitorData": "v%3D" },
            "videoDetails": { "videoId": "song" },
            "playerConfig": { "mediaCommonConfig": { "mediaUstreamerRequestConfig": { "videoPlaybackUstreamerConfig": "AQID" } } },
            "streamingData": {
                "serverAbrStreamingUrl": "https://r1.googlevideo.com/videoplayback?n=x&cver=2.1",
                "adaptiveFormats": [
                    { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "lastModified": "12", "contentLength": "1000", "approxDurationMs": "2500" },
                    { "itag": 140, "mimeType": "audio/mp4", "url": "https://own" },
                    { "itag": 136, "mimeType": "video/mp4" }
                ]
            }
        });
        fill(&mut d, 56, true);
        let all = &d["streamingData"]["adaptiveFormats"];
        let url = all[0]["url"].as_str().unwrap();
        assert!(is(url) && !is(all[1]["url"].as_str().unwrap()));
        assert!(all[2].get("url").is_none());
        assert_eq!(param(url, "vd").as_deref(), Some("v%3D"));
        assert_eq!(param(url, "dur").as_deref(), Some("2.5"));
        // rozwiązane `n` nie może zgubić tego, co jest za krzyżykiem
        let url = crate::player::set_param(url, "n", "solved");
        let song = Song::new(&url, "ua").unwrap();
        assert_eq!((song.total, song.ms, song.itag), (1000, 2500, 251));
        assert_eq!((song.video.as_str(), song.signed), ("song", true));
        assert_eq!(song.config, [1, 2, 3]);
        let base = song.talk().base.clone();
        assert!(base.contains("n=solved") && !base.contains('#'));
        assert_eq!(song.time_of(500), 1250);
    }
}
