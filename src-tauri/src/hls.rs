//! Zapasowa droga HLS, gdy googlevideo ucina albo odrzuca zwykłe pliki. Lista kawałków nie podaje ich rozmiarów,
//! więc dźwięk wychodzi jako Matroska ze stałym miejscem na każdy: silnik zna długość i przewija jak zwykły plik.
use std::collections::VecDeque;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{header, StatusCode};
use axum::response::Response;
use futures_util::{Stream, StreamExt};

use crate::player::DirectAudio;
use crate::stream_proxy::{allowed_upstream, other_host, parse_range, send_upstream};

/// Adres listy kawałków jednej ścieżki.
pub fn is(url: &str) -> bool {
    url.contains("/api/manifest/hls_playlist/")
}

/// Err(true): odmowa, więc pomoże tylko nowy adres.
async fn get(url: &str, ua: &str) -> Result<Bytes, bool> {
    if !allowed_upstream(url) {
        return Err(false);
    }
    let other = other_host(url);
    for (i, wait) in [0, 500, 1500].into_iter().enumerate() {
        tokio::time::sleep(Duration::from_millis(wait)).await;
        let to = other.as_deref().filter(|_| i == 1).unwrap_or(url);
        let Ok(r) = send_upstream(to, ua, None).await else {
            continue;
        };
        match r.status().as_u16() {
            s @ (403 | 410 | 429) => {
                crate::pace::count(s);
                return Err(s != 429);
            }
            200 => {
                if let Ok(b) = r.bytes().await {
                    return Ok(b);
                }
            }
            _ => {}
        }
    }
    Err(false)
}

async fn text(url: &str, ua: &str) -> Result<String, bool> {
    let b = get(url, ua).await?;
    String::from_utf8(b.into()).map_err(|_| false)
}

fn attr<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let at = line.match_indices(key).find(|(i, _)| {
        let before = line[..*i].ends_with([':', ',']);
        before && line[i + key.len()..].starts_with('=')
    })?;
    let rest = &line[at.0 + key.len() + 1..];
    match rest.strip_prefix('"') {
        Some(q) => q.split('"').next(),
        None => rest.split(',').next(),
    }
}

/// Lista kawałków dźwięku: ok. 128 kb/s albo mała, w wybranym języku, a bez wyboru w oryginalnym.
fn audio_uri<'a>(master: &'a str, small: bool, track: Option<&str>) -> Option<&'a str> {
    let all: Vec<&str> = master
        .lines()
        .filter(|l| l.starts_with("#EXT-X-MEDIA:") && attr(l, "TYPE") == Some("AUDIO"))
        .collect();
    let of = |group: &str| {
        let mine = || all.iter().filter(|l| attr(l, "GROUP-ID") == Some(group));
        mine()
            .find(|l| track.is_some() && attr(l, "YT-EXT-AUDIO-CONTENT-ID") == track)
            .or_else(|| mine().find(|l| attr(l, "DEFAULT") == Some("YES")))
            .or_else(|| mine().next())
    };
    let order = if small {
        ["233", "234"]
    } else {
        ["234", "233"]
    };
    attr(order.into_iter().find_map(of)?, "URI")
}

/// Lista kawałków obrazu H.264, najwyższa do `max_h`.
fn video_uri(master: &str, max_h: u32) -> Option<&str> {
    let mut lines = master.lines();
    let mut best: Option<(u32, &str)> = None;
    while let Some(l) = lines.next() {
        if !l.starts_with("#EXT-X-STREAM-INF:") {
            continue;
        }
        let uri = lines.next()?;
        let height = attr(l, "RESOLUTION")
            .and_then(|r| r.split_once('x')?.1.parse::<u32>().ok())
            .filter(|h| *h <= max_h);
        let avc = attr(l, "CODECS").is_some_and(|c| c.starts_with("avc1"));
        if let Some(h) = height.filter(|h| avc && best.is_none_or(|b| *h > b.0)) {
            best = Some((h, uri));
        }
    }
    best.map(|b| b.1)
}

/// Adres listy kawałków dźwięku z manifestu filmu.
pub async fn audio(master: &str, ua: &str, small: bool, track: Option<&str>) -> Option<String> {
    let master = text(master, ua).await.ok()?;
    audio_uri(&master, small, track).map(str::to_string)
}

struct List {
    urls: Vec<String>,
    /// Początek każdego kawałka w sekundach i na końcu długość całości.
    begins: Vec<f64>,
}

fn list(text: &str) -> Option<List> {
    // bez tego znacznika lista rośnie, czyli to transmisja na żywo
    text.contains("#EXT-X-ENDLIST").then_some(())?;
    let (mut urls, mut begins, mut at) = (Vec::new(), vec![0.0], 0.0);
    for l in text.lines() {
        if let Some(d) = l.strip_prefix("#EXTINF:") {
            let d: f64 = d.split(',').next()?.trim().parse().ok()?;
            at += Some(d).filter(|d| *d > 0.0 && *d < 60.0)?;
            begins.push(at);
        } else if l.starts_with("https://") {
            urls.push(l.trim().to_string());
        }
    }
    (!urls.is_empty() && begins.len() == urls.len() + 1).then_some(List { urls, begins })
}

/// Pole ze ścieżki adresu HLS: `/klucz/wartość/`.
pub fn param(url: &str, key: &str) -> Option<String> {
    let mut parts = url.split('?').next()?.split('/').skip(3);
    parts.find(|p| *p == key)?;
    let v = parts.next()?.replace("%2C", ",").replace("%3D", "=");
    Some(v.replace("%3B", ";"))
}

/// Dane oryginalnego pliku z adresu listy: `sgoap/clen=…;dur=…`.
fn original(url: &str, key: &str) -> Option<f64> {
    let q = param(url, "sgoap")?;
    let of = |p: &str| p.strip_prefix(key)?.strip_prefix('=')?.parse().ok();
    q.split(';').find_map(of).filter(|n| *n > 0.0)
}

pub fn secs(url: &str) -> Option<f64> {
    original(url, "dur")
}

/// Bajty na sekundę oryginalnego pliku.
fn rate(url: &str) -> f64 {
    match (original(url, "clen"), secs(url)) {
        (Some(n), Some(d)) => (n / d).clamp(1000.0, 64_000.0),
        _ if small(url) => 6_200.0,
        _ => 16_400.0,
    }
}

/// Itag 233 to HE-AAC 48 kb/s, 234 to AAC 128 kb/s.
fn small(url: &str) -> bool {
    param(url, "itag").as_deref() == Some("233")
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Aac {
    object: u8,
    rate: u8,
    channels: u8,
}

const RATES: [u32; 13] = [
    96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
];
const FRAME: f64 = 1024.0;

impl Aac {
    fn hz(self) -> f64 {
        RATES.get(self.rate as usize).copied().unwrap_or(44100) as f64
    }

    /// AudioSpecificConfig; rdzeń do 24 kHz to u YouTube zawsze HE-AAC, co trzeba powiedzieć dekoderowi wprost.
    fn config(self) -> Vec<u8> {
        let (r, c) = (self.rate as u32, self.channels as u32);
        if r < 6 {
            let v = (self.object as u32) << 11 | r << 7 | c << 3;
            return (v as u16).to_be_bytes().to_vec();
        }
        let v = 5 << 27 | r << 23 | c << 19 | (r - 3) << 15 | (self.object as u32) << 10;
        v.to_be_bytes().to_vec()
    }
}

/// Bajty znacznika ID3 na początku kawałka.
fn tag_len(seg: &[u8]) -> Option<usize> {
    if !seg.starts_with(b"ID3") {
        return Some(0);
    }
    let n = seg.get(6..10)?.iter().fold(0, |a, b| a << 7 | *b as usize);
    (10 + n < seg.len()).then_some(10 + n)
}

/// Kawałki transmisji różnią się w adresie samym numerem, a pełna lista to 0,9 MB na każde pytanie.
struct Live {
    list: DirectAudio,
    id: String,
    /// Adres przed numerem i za nim, następny numer oraz chwila, w której będzie gotowy.
    next: Option<(String, String, u64, tokio::time::Instant)>,
    every: Duration,
    misses: u32,
}

// tyle ostatnich kawałków na start: 15 s zapasu na słabsze Wi-Fi, a opóźnienie w radiu nie przeszkadza
const BEHIND: u64 = 3;

/// Adres przed numerem kawałka, numer i reszta adresu.
fn numbered(url: &str) -> Option<(&str, u64, &str)> {
    let at = url.find("/sq/")? + 4;
    let end = at + url[at..].find('/')?;
    Some((&url[..at], url[at..end].parse().ok()?, &url[end..]))
}

impl Live {
    async fn start(&mut self) -> Option<()> {
        let text = match text(&self.list.url, &self.list.user_agent).await {
            Err(true) => {
                self.list = crate::player::live_list(&self.id, true).await?;
                text(&self.list.url, &self.list.user_agent).await.ok()?
            }
            t => t.ok()?,
        };
        // z tym znacznikiem transmisja już się skończyła
        let last = text.lines().rfind(|l| l.starts_with("https://"));
        let last = last.filter(|_| !text.contains("#EXT-X-ENDLIST"))?;
        let (head, n, tail) = numbered(last)?;
        let secs = param(last, "dur").and_then(|d| d.parse::<f64>().ok());
        self.every = Duration::from_secs_f64(secs.unwrap_or(5.0).clamp(1.0, 10.0));
        let first = (n + 1).saturating_sub(BEHIND);
        let behind = self.every * n.saturating_sub(first) as u32;
        let ready = tokio::time::Instant::now().checked_sub(behind);
        let ready = ready.unwrap_or_else(tokio::time::Instant::now);
        self.next = Some((head.into(), tail.into(), first, ready));
        Some(())
    }

    async fn piece(&mut self) -> Option<Bytes> {
        loop {
            if self.next.is_none() {
                self.start().await?;
            }
            let (head, tail, n, ready) = self.next.as_mut()?;
            // po uśpieniu komputera gra to, co leci teraz, zamiast ściągać całą przerwę
            if ready.elapsed() > Duration::from_secs(60) {
                self.next = None;
                continue;
            }
            tokio::time::sleep_until(*ready).await;
            let got = get(&format!("{head}{n}{tail}"), &self.list.user_agent).await;
            *n += 1;
            *ready += self.every;
            if let Some((seg, at)) = got.ok().and_then(|s| tag_len(&s).map(|at| (s, at))) {
                self.misses = 0;
                return Some(seg.slice(at..));
            }
            // zgubiony kawałek słychać mniej niż przerwę; po dwóch z rzędu adresy pewnie wygasły
            self.misses += 1;
            if self.misses > 6 {
                return None;
            }
            if self.misses > 1 {
                self.next = None;
            }
        }
    }
}

/// Dźwięk transmisji na żywo jako jeden ciąg ramek ADTS, taki sam jak ze stacji radiowej.
pub async fn live(id: &str) -> Option<impl Stream<Item = io::Result<Bytes>>> {
    let mut l = Live {
        list: crate::player::live_list(id, false).await?,
        id: id.to_string(),
        next: None,
        every: Duration::ZERO,
        misses: 0,
    };
    // odmowa na starcie ma dać błąd od razu, a nie puste połączenie
    let first = l.piece().await?;
    let rest = futures_util::stream::unfold(l, |mut l| async move { Some((l.piece().await?, l)) });
    let all = futures_util::stream::once(async move { first }).chain(rest);
    Some(all.map(Ok))
}

struct Piece<'a> {
    aac: Aac,
    /// Czas pierwszej ramki w ms ze znacznika ID3.
    start: Option<f64>,
    frames: Vec<&'a [u8]>,
}

/// Kawałek dźwięku HLS: znacznik ID3 z czasem, a za nim ramki AAC w ADTS.
fn piece(seg: &[u8]) -> Option<Piece<'_>> {
    let (mut p, mut start) = (tag_len(seg)?, None);
    if p > 0 {
        let tag = &seg[10..p];
        const OWNER: &[u8] = b"com.apple.streaming.transportStreamTimestamp\0";
        start = tag
            .windows(OWNER.len())
            .position(|w| w == OWNER)
            .and_then(|i| {
                tag.get(i + OWNER.len()..i + OWNER.len() + 8)?
                    .try_into()
                    .ok()
            })
            .map(|b| u64::from_be_bytes(b) as f64 / 90.0);
    }
    let (mut aac, mut frames) = (None, Vec::new());
    while p < seg.len() {
        let h = seg.get(p..p + 7)?;
        if h[0] != 0xff || h[1] & 0xf6 != 0xf0 {
            return None;
        }
        let len = (h[3] as usize & 3) << 11 | (h[4] as usize) << 3 | h[5] as usize >> 5;
        let skip = if h[1] & 1 == 1 { 7 } else { 9 };
        let now = Aac {
            object: (h[2] >> 6) + 1,
            rate: h[2] >> 2 & 15,
            channels: (h[2] & 1) << 2 | h[3] >> 6,
        };
        if *aac.get_or_insert(now) != now {
            return None;
        }
        frames.push(seg.get(p + skip..p + len)?);
        p += len;
    }
    Some(Piece {
        aac: aac?,
        start,
        frames,
    })
}

const CLUSTER: [u8; 4] = [0x1f, 0x43, 0xb6, 0x75];
// najkrótsza wypełniacz: znacznik i ośmiobajtowy rozmiar
const FILL: usize = 9;

fn size(n: usize) -> [u8; 8] {
    (1u64 << 56 | n as u64).to_be_bytes()
}

fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
    [id, &size(body.len()), body].concat()
}

fn num(id: &[u8], v: u64) -> Vec<u8> {
    el(id, &v.to_be_bytes())
}

/// Nagłówek z indeksem kawałków i początki ich miejsc w pliku, na końcu rozmiar całości.
fn head(aac: Aac, begins: &[f64], rate: f64) -> (Vec<u8>, Vec<u64>) {
    let real = |id: &[u8], v: f64| el(id, &v.to_be_bytes());
    let secs = begins.last().copied().unwrap_or(0.0);
    let ebml = [
        num(&[0x42, 0x86], 1),
        num(&[0x42, 0xf7], 1),
        num(&[0x42, 0xf2], 4),
        num(&[0x42, 0xf3], 8),
        el(&[0x42, 0x82], b"matroska"),
        num(&[0x42, 0x87], 4),
        num(&[0x42, 0x85], 2),
    ]
    .concat();
    let info = [
        num(&[0x2a, 0xd7, 0xb1], 1_000_000),
        real(&[0x44, 0x89], secs * 1000.0),
        el(&[0x4d, 0x80], b"zenith"),
        el(&[0x57, 0x41], b"zenith"),
    ]
    .concat();
    let sound = [
        real(&[0xb5], aac.hz()),
        num(&[0x9f], aac.channels.max(1) as u64),
    ]
    .concat();
    let track = [
        num(&[0xd7], 1),
        num(&[0x73, 0xc5], 1),
        num(&[0x83], 2),
        num(&[0x23, 0xe3, 0x83], (FRAME * 1e9 / aac.hz()) as u64),
        el(&[0x86], b"A_AAC"),
        el(&[0x63, 0xa2], &aac.config()),
        el(&[0xe1], &sound),
    ]
    .concat();
    let mut body = el(&[0x15, 0x49, 0xa9, 0x66], &info);
    body.extend(el(&[0x16, 0x54, 0xae, 0x6b], &el(&[0xae], &track)));
    let cue = |t: f64, at: u64| {
        let place = [num(&[0xf7], 1), num(&[0xf1], at)].concat();
        let point = [num(&[0xb3], (t * 1000.0) as u64), el(&[0xb7], &place)].concat();
        el(&[0xbb], &point)
    };
    let pieces = begins.len() - 1;
    let mut at = (body.len() + 4 + 8 + pieces * cue(0.0, 0).len()) as u64;
    let (mut cues, mut slots) = (Vec::new(), Vec::with_capacity(begins.len()));
    for w in begins.windows(2) {
        cues.extend(cue(w[0], at));
        slots.push(at);
        // strumienie YouTube mają stałą przepływność: w 10 nagraniach kawałek był największy o 5% ponad średnią
        at += ((w[1] - w[0]) * rate * 1.1) as u64 + 4096;
    }
    slots.push(at);
    body.extend(el(&[0x1c, 0x53, 0xbb, 0x6b], &cues));
    let mut out = el(&[0x1a, 0x45, 0xdf, 0xa3], &ebml);
    out.extend([0x18, 0x53, 0x80, 0x67]);
    out.extend(size(at as usize));
    let data = out.len() as u64;
    out.extend(body);
    (out, slots.into_iter().map(|s| s + data).collect())
}

/// Ramki jednego kawałka w miejscu o rozmiarze `room`, dopełnione pustym elementem.
fn cluster(p: &Piece, begin: f64, room: usize) -> Vec<u8> {
    let begin = begin * 1000.0;
    let start = p.start.filter(|t| (t - begin).abs() < 1000.0);
    let mut out = Vec::with_capacity(room);
    out.extend(CLUSTER);
    out.extend(size(room - 12));
    out.extend(num(&[0xe7], start.unwrap_or(begin).round() as u64));
    for (i, f) in p.frames.iter().enumerate() {
        if out.len() + f.len() + 7 + FILL > room {
            // nadmiar ramek przepada; liczyć miejsca z `slices` w adresach, gdy ten wpis pojawi się w logach
            crate::diag::warn(format!("[hls] {} frames over room", p.frames.len() - i));
            break;
        }
        let at = (i as f64 * FRAME * 1000.0 / p.aac.hz()).round() as i16;
        out.push(0xa3);
        out.extend((0x4000 | (f.len() + 4) as u16).to_be_bytes());
        out.push(0x81);
        out.extend(at.to_be_bytes());
        out.push(0x80);
        out.extend_from_slice(f);
    }
    out.push(0xec);
    out.extend(size(room - out.len() - 8));
    out.resize(room, 0);
    out
}

pub struct Song {
    ua: String,
    small: bool,
    aac: Aac,
    urls: Mutex<Vec<String>>,
    begins: Vec<f64>,
    head: Bytes,
    slots: Vec<u64>,
    first: Bytes,
    renewals: tokio::sync::Mutex<u8>,
}

type Opened = VecDeque<(String, Arc<Song>)>;

// grany, następny i jeden pobierany; każdy trzyma tylko pierwszy kawałek, ok. 100 KB
const MAX_OPEN: usize = 3;

fn opened() -> MutexGuard<'static, Opened> {
    static OPENED: Mutex<Opened> = Mutex::new(VecDeque::new());
    OPENED.lock().unwrap_or_else(|p| p.into_inner())
}

pub async fn open(url: &str, ua: &str) -> Option<Arc<Song>> {
    let known = opened()
        .iter()
        .find(|(u, _)| u == url)
        .map(|(_, s)| s.clone());
    if known.is_some() {
        return known;
    }
    let list = list(&text(url, ua).await.ok()?)?;
    let first = get(&list.urls[0], ua).await.ok()?;
    let song = Arc::new(Song::new(url, ua, list, first)?);
    let mut all = opened();
    all.push_back((url.to_string(), song.clone()));
    if all.len() > MAX_OPEN {
        all.pop_front();
    }
    Some(song)
}

impl Song {
    fn new(url: &str, ua: &str, list: List, first: Bytes) -> Option<Self> {
        let aac = piece(&first)?.aac;
        let (head, slots) = head(aac, &list.begins, rate(url));
        Some(Song {
            ua: ua.to_string(),
            small: small(url),
            aac,
            urls: Mutex::new(list.urls),
            begins: list.begins,
            head: head.into(),
            slots,
            first,
            renewals: tokio::sync::Mutex::new(3),
        })
    }

    fn total(&self) -> u64 {
        self.slots.last().copied().unwrap_or(0)
    }

    fn url(&self, i: usize) -> String {
        self.urls.lock().unwrap_or_else(|p| p.into_inner())[i].clone()
    }

    /// Adresy wygasły w trakcie grania: nowa lista tego samego nagrania ma te same kawałki.
    async fn renew(&self, id: &str, i: usize, failed: &str) -> bool {
        let mut left = self.renewals.lock().await;
        if self.url(i) != failed {
            return true;
        }
        if *left == 0 {
            return false;
        }
        *left -= 1;
        let Some(new) = crate::player::fresh_hls(id, self.small).await else {
            return false;
        };
        let got = text(&new.url, &new.user_agent).await.ok();
        let Some(got) = got
            .and_then(|t| list(&t))
            .filter(|l| l.begins == self.begins)
        else {
            return false;
        };
        *self.urls.lock().unwrap_or_else(|p| p.into_inner()) = got.urls;
        true
    }

    async fn slot(&self, id: &str, i: usize) -> io::Result<Bytes> {
        let failed = || io::Error::other(format!("hls piece {i} failed"));
        let mut raw = (i == 0).then(|| self.first.clone());
        for _ in 0..3 {
            if raw.is_some() {
                break;
            }
            let url = self.url(i);
            raw = match get(&url, &self.ua).await {
                Ok(b) => Some(b),
                Err(true) if self.renew(id, i, &url).await => None,
                Err(_) => return Err(failed()),
            };
        }
        let raw = raw.ok_or_else(failed)?;
        let p = piece(&raw).filter(|p| p.aac == self.aac);
        let room = (self.slots[i + 1] - self.slots[i]) as usize;
        Ok(cluster(&p.ok_or_else(failed)?, self.begins[i], room).into())
    }

    /// Bajty `start..=last` pliku; kolejne kawałki przychodzą po trzy naraz.
    fn stream(
        self: Arc<Self>,
        id: String,
        start: u64,
        last: u64,
    ) -> impl Stream<Item = io::Result<Bytes>> + Send + 'static {
        let end = last + 1;
        let cut = move |at: u64, b: Bytes| {
            let n = b.len() as u64;
            let (a, z) = (start.clamp(at, at + n), end.clamp(at, at + n));
            b.slice((a - at) as usize..(z - at) as usize)
        };
        let head = cut(0, self.head.clone());
        let from = self.slots.partition_point(|s| *s <= start).max(1) - 1;
        let to = self.slots.partition_point(|s| *s < end);
        let to = to.min(self.slots.len() - 1).max(from);
        let pieces = futures_util::stream::iter(from..to).map(move |i| {
            let (s, id) = (self.clone(), id.clone());
            async move { Ok(cut(s.slots[i], s.slot(&id, i).await?)) }
        });
        futures_util::stream::iter((!head.is_empty()).then_some(Ok(head))).chain(pieces.buffered(3))
    }
}

/// Odpowiedź lokalnego proxy; dla silnika i pobierania to zwykły plik z zakresami.
pub async fn respond(
    id: &str,
    url: &str,
    ua: &str,
    range: Option<&str>,
) -> Result<Response, StatusCode> {
    // pobieranie ma w kluczu jeszcze numer jakości
    let id = id.split('/').next().unwrap_or(id);
    let Some(song) = open(url, ua).await else {
        crate::stream::evict_cached_url(id);
        return Err(StatusCode::BAD_GATEWAY);
    };
    let total = song.total();
    let want = range.and_then(parse_range);
    let (start, end) = want.unwrap_or((0, None));
    let last = end.unwrap_or(u64::MAX).min(total - 1);
    if start > last {
        return Err(StatusCode::RANGE_NOT_SATISFIABLE);
    }
    let mut b = Response::builder()
        .header(header::CONTENT_TYPE, "audio/x-matroska")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::CONTENT_LENGTH, last - start + 1);
    if want.is_some() {
        b = b.status(StatusCode::PARTIAL_CONTENT).header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{last}/{total}"),
        );
    }
    b.body(Body::from_stream(song.stream(id.to_string(), start, last)))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// Cały obraz teledysku do pliku; true, gdy się udało.
pub async fn save_video(master: &str, ua: &str, max_h: u32, path: &Path) -> Result<bool, String> {
    use tokio::io::AsyncWriteExt;
    let refused = |_| "hls refused".to_string();
    let master = text(master, ua).await.map_err(refused)?;
    let Some(url) = video_uri(&master, max_h) else {
        return Ok(false);
    };
    let Some(list) = list(&text(url, ua).await.map_err(refused)?) else {
        return Ok(false);
    };
    let err = |e: io::Error| e.to_string();
    // create_new nie pójdzie za podłożonym dowiązaniem
    let mut new = tokio::fs::OpenOptions::new();
    let file = new.write(true).create_new(true).open(path).await;
    let file = file.map_err(err)?;
    let mut file = tokio::io::BufWriter::with_capacity(1 << 20, file);
    let ua = ua.to_string();
    let mut all = futures_util::stream::iter(list.urls)
        .map(move |u| {
            let ua = ua.clone();
            async move { get(&u, &ua).await }
        })
        .buffered(4);
    let mut clock = Clock::default();
    while let Some(b) = all.next().await {
        let ts = clock.add(&b.map_err(refused)?);
        file.write_all(&ts).await.map_err(err)?;
    }
    file.flush().await.map_err(err)?;
    Ok(true)
}

/// Kawałki MPEG-TS z YouTube nie mają zegara PCR, bez którego Media Foundation nie odda ani jednej klatki.
#[derive(Default)]
struct Clock {
    started: bool,
}

const TS: usize = 188;

fn pid(k: &[u8]) -> u16 {
    u16::from_be_bytes([k[1], k[2]]) & 0x1fff
}

fn crc(b: &[u8]) -> u32 {
    b.iter().fold(!0, |c, x| {
        (0..8).fold(c ^ (*x as u32) << 24, |c, _| {
            (c << 1) ^ if c >> 31 == 1 { 0x04c1_1db7 } else { 0 }
        })
    })
}

impl Clock {
    /// Pakiet z samym zegarem przed każdą klatką i wpis w tabeli programu, gdzie go szukać.
    fn add(&mut self, seg: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(seg.len() + seg.len() / 8);
        let mut video = 0;
        for k in seg.as_chunks::<TS>().0 {
            let mut k = *k;
            let begins = k[1] & 0x40 != 0;
            let body = match k[3] & 0x20 {
                0 => 4,
                _ => 5 + k[4] as usize,
            };
            // tabela programu: jedna ścieżka H.264 (0x1b), zaraz za polem z numerem ścieżki zegara
            let map = body + 1 + *k.get(body).unwrap_or(&0) as usize;
            if begins && k.get(map) == Some(&2) && k.get(map + 12) == Some(&0x1b) {
                let end = map + 3 + ((k[map + 1] as usize & 15) << 8 | k[map + 2] as usize);
                if (map + 17..=TS).contains(&end) {
                    video = pid(&k[map + 12..]);
                    k[map + 8] = 0xe0 | (video >> 8) as u8;
                    k[map + 9] = video as u8;
                    let sum = crc(&k[map..end - 4]);
                    k[end - 4..end].copy_from_slice(&sum.to_be_bytes());
                }
            }
            if begins && video != 0 && pid(&k) == video {
                if let Some(t) = decode_time(&k[body.min(TS)..]) {
                    let t = if self.started { t } else { 0 };
                    self.started = true;
                    let mut c = [0xff; TS];
                    c[..6].copy_from_slice(&[
                        0x47,
                        k[1] & 0x1f,
                        k[2],
                        0x20 | k[3].wrapping_sub(1) & 15,
                        183,
                        0x10,
                    ]);
                    c[6..12].copy_from_slice(&(t << 15 | 0x7e00).to_be_bytes()[2..]);
                    out.extend(c);
                }
            }
            out.extend(k);
        }
        out
    }
}

/// Czas dekodowania z nagłówka PES, w jednostkach 1/90000 s.
fn decode_time(pes: &[u8]) -> Option<u64> {
    pes.starts_with(&[0, 0, 1]).then_some(())?;
    let at = match pes.get(7)? >> 6 {
        3 => 14,
        2 => 9,
        _ => return None,
    };
    let b: [u64; 5] = std::array::from_fn(|i| pes.get(at + i).copied().unwrap_or(0) as u64);
    Some((b[0] >> 1 & 7) << 30 | b[1] << 22 | (b[2] >> 1) << 15 | b[3] << 7 | b[4] >> 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASTER: &str = "#EXTM3U
#EXT-X-MEDIA:URI=\"https://manifest.googlevideo.com/a/233/en\",TYPE=AUDIO,GROUP-ID=\"233\",NAME=\"a, b\",DEFAULT=NO,YT-EXT-AUDIO-CONTENT-ID=\"en-US.4\"
#EXT-X-MEDIA:URI=\"https://manifest.googlevideo.com/a/234/en\",TYPE=AUDIO,GROUP-ID=\"234\",NAME=\"English\",DEFAULT=YES,YT-EXT-AUDIO-CONTENT-ID=\"en-US.4\"
#EXT-X-MEDIA:URI=\"https://manifest.googlevideo.com/a/234/pl\",TYPE=AUDIO,GROUP-ID=\"234\",NAME=\"polski\",DEFAULT=NO,YT-EXT-AUDIO-CONTENT-ID=\"pl.3\"
#EXT-X-STREAM-INF:BANDWIDTH=1,CODECS=\"avc1.4D401E,mp4a.40.2\",RESOLUTION=640x360,AUDIO=\"234\"
https://manifest.googlevideo.com/v/230
#EXT-X-STREAM-INF:BANDWIDTH=1,CODECS=\"vp09.00.21.08,mp4a.40.2\",RESOLUTION=640x360,AUDIO=\"234\"
https://manifest.googlevideo.com/v/605
#EXT-X-STREAM-INF:BANDWIDTH=2,CODECS=\"avc1.4D401F,mp4a.40.2\",RESOLUTION=1280x720,AUDIO=\"234\"
https://manifest.googlevideo.com/v/232
";

    #[test]
    fn the_right_track_comes_out_of_the_manifest() {
        let tail = |u: Option<&str>| u.map(|u| u.rsplit("com/").next().unwrap().to_string());
        let audio = |small, track| tail(audio_uri(MASTER, small, track));
        assert_eq!(audio(false, None).as_deref(), Some("a/234/en"));
        assert_eq!(audio(false, Some("pl.3")).as_deref(), Some("a/234/pl"));
        assert_eq!(audio(true, Some("pl.3")).as_deref(), Some("a/233/en"));
        let video = |h| tail(video_uri(MASTER, h));
        assert_eq!(video(480).as_deref(), Some("v/230"));
        assert_eq!(video(1080).as_deref(), Some("v/232"));
        assert_eq!(video(144), None);
    }

    #[test]
    fn a_live_piece_is_found_by_its_number_and_loses_only_its_tag() {
        let url = "https://a.googlevideo.com/videoplayback/itag/234/playlist/index.m3u8/sq/937960/goap/x/file/seg.ts";
        let (head, n, tail) = numbered(url).unwrap();
        assert_eq!((format!("{head}{n}{tail}").as_str(), n), (url, 937960));
        assert_eq!(numbered("https://a/sq/x/1"), None);
        assert_eq!(numbered("https://a/1"), None);
        let tag = [b"ID3\x03\0\0\0\0\x01\x02".to_vec(), vec![7; 130]].concat();
        assert_eq!(tag_len(&[tag.clone(), vec![0xff]].concat()), Some(140));
        assert_eq!((tag_len(&tag), tag_len(&[0xff, 0xf1])), (None, Some(0)));
    }

    #[test]
    fn only_a_finished_list_is_taken() {
        let body = "#EXTM3U\n#EXTINF:5.25,\nhttps://a/1\n#EXTINF:4.75,\nhttps://a/2\n";
        assert!(list(body).is_none(), "transmisja na żywo");
        let l = list(&format!("{body}#EXT-X-ENDLIST\n")).unwrap();
        assert_eq!((l.urls.len(), l.begins), (2, vec![0.0, 5.25, 10.0]));
        let url = "https://m/api/manifest/hls_playlist/itag/234/sgoap/clen%3D3000000%3Bdur%3D200.0/x/index.m3u8";
        assert_eq!(
            (rate(url), secs(url), small(url)),
            (15000.0, Some(200.0), false)
        );
    }

    fn adts(payload: &[u8]) -> Vec<u8> {
        let n = payload.len() + 7;
        let mut f = vec![0xff, 0xf1, 0x50, 0x80 | (n >> 11) as u8];
        f.extend([(n >> 3) as u8, (n << 5) as u8 | 0x1f, 0xfc]);
        f.extend(payload);
        f
    }

    /// Cisza AAC-LC stereo: pusta para kanałów i znacznik końca.
    const SILENCE: [u8; 6] = [0x21, 0x10, 0x04, 0x60, 0x8c, 0x1c];

    fn segment(first: u64, frames: usize) -> Vec<u8> {
        let mut priv_ = b"PRIV".to_vec();
        let mut body = b"com.apple.streaming.transportStreamTimestamp\0".to_vec();
        body.extend((first * 1024 * 90_000 / 44_100).to_be_bytes());
        priv_.extend((body.len() as u32).to_be_bytes());
        priv_.extend([0, 0]);
        priv_.extend(body);
        let mut out = b"ID3\x04\0\0\0\0\0".to_vec();
        out.push(priv_.len() as u8);
        out.extend(priv_);
        (0..frames).for_each(|_| out.extend(adts(&SILENCE)));
        out
    }

    #[test]
    fn a_broken_piece_never_panics() {
        // tabela programu ze ścieżką H.264 i klatka tej ścieżki z czasem dekodowania
        let mut ts = vec![0xff; 2 * TS];
        ts[..5].copy_from_slice(&[0x47, 0x50, 0, 0x10, 0]);
        ts[5..13].copy_from_slice(&[2, 0xb0, 18, 0, 1, 0xc1, 0, 0]);
        ts[13..22].copy_from_slice(&[0xe1, 0, 0xf0, 0, 0x1b, 0xe1, 0, 0xf0, 0]);
        ts[TS..TS + 4].copy_from_slice(&[0x47, 0x41, 0, 0x10]);
        ts[TS + 4..TS + 13].copy_from_slice(&[0, 0, 1, 0xe0, 0, 0, 0x80, 0xc0, 10]);
        assert_eq!(Clock::default().add(&ts).len(), 3 * TS);
        crate::mangled::bytes(&[segment(0, 3), ts], |b| {
            if let Some(p) = piece(b) {
                cluster(&p, 0.0, 4096);
            }
            Clock::default().add(b);
            let text = String::from_utf8_lossy(b);
            list(&format!("{MASTER}{text}#EXT-X-ENDLIST"));
        });
    }

    fn song() -> (Arc<Song>, Vec<Vec<u8>>) {
        // 3 kawałki po 100 ramek, czyli po 2,322 s
        let secs = 100.0 * 1024.0 / 44_100.0;
        let segs: Vec<_> = (0..3).map(|i| segment(i * 100, 100)).collect();
        let list = List {
            urls: vec![String::new(); 3],
            begins: (0..4).map(|i| i as f64 * secs).collect(),
        };
        let first = Bytes::from(segs[0].clone());
        (Arc::new(Song::new("", "", list, first).unwrap()), segs)
    }

    fn whole() -> Vec<u8> {
        let (s, segs) = song();
        let mut out = s.head.to_vec();
        for (i, seg) in segs.iter().enumerate() {
            let room = (s.slots[i + 1] - s.slots[i]) as usize;
            out.extend(cluster(&piece(seg).unwrap(), s.begins[i], room));
        }
        assert_eq!(out.len() as u64, s.total());
        out
    }

    #[test]
    fn the_pieces_make_one_file_with_a_length_and_exact_seeking() {
        use symphonia::core::formats::{SeekMode, SeekTo};
        use symphonia::core::io::MediaSourceStream;
        let src = MediaSourceStream::new(Box::new(io::Cursor::new(whole())), Default::default());
        let probe = symphonia::default::get_probe();
        let got = probe
            .format(
                &Default::default(),
                src,
                &Default::default(),
                &Default::default(),
            )
            .unwrap();
        let mut f = got.format;
        let p = &f.tracks()[0].codec_params;
        assert_eq!(p.codec, symphonia::core::codecs::CODEC_TYPE_AAC);
        assert_eq!(p.sample_rate, Some(44_100));
        assert_eq!(p.extra_data.as_deref(), Some(&[0x12, 0x10][..]));
        let base = p.time_base.unwrap();
        let end = base.calc_time(p.n_frames.unwrap());
        assert!(
            (end.seconds as f64 + end.frac - 6.966).abs() < 0.01,
            "{end:?}"
        );
        let mut packets = Vec::new();
        while let Ok(p) = f.next_packet() {
            packets.push((p.ts(), p.data.len()));
        }
        assert_eq!(packets.len(), 300);
        assert_eq!(packets[299], (6943, SILENCE.len()));
        let time = symphonia::core::units::Time::from(5.0);
        let to = SeekTo::Time {
            time,
            track_id: None,
        };
        let at = f.seek(SeekMode::Accurate, to).unwrap().actual_ts;
        assert!((4950..=5000).contains(&at), "{at}");
    }

    #[tokio::test]
    async fn any_range_reads_the_same_bytes() {
        let (s, _) = song();
        let all = whole();
        // tylko pierwszy kawałek jest w pamięci, reszta wymagałaby sieci
        let end = s.slots[1] as usize;
        for (a, b) in [
            (0, end),
            (3, 90),
            (100, end - 1),
            (s.slots[0] as usize + 5, end - 9),
        ] {
            let mut got = Vec::new();
            let mut st = Box::pin(s.clone().stream("x".into(), a as u64, b as u64 - 1));
            while let Some(c) = st.next().await {
                got.extend(c.unwrap());
            }
            assert!(got == all[a..b], "{a}..{b}: {}", got.len());
        }
    }

    #[test]
    fn the_small_track_says_it_is_he_aac() {
        let a = |object, rate, channels| Aac {
            object,
            rate,
            channels,
        };
        assert_eq!(a(2, 4, 2).config(), [0x12, 0x10]);
        assert_eq!(a(2, 7, 2).config(), [0x2b, 0x92, 0x08, 0x00]);
    }

    #[test]
    fn video_pieces_get_a_clock() {
        let packet = |pid: u16, head: u8, body: &[u8]| {
            let mut k = [0xff; TS];
            k[..4].copy_from_slice(&[0x47, 0x40 | (pid >> 8) as u8, pid as u8, head]);
            k[4..4 + body.len()].copy_from_slice(body);
            k
        };
        // tabela programu bez zegara (0x1fff) z jedną ścieżką H.264 na 0x100
        let mut pmt = vec![
            0, 2, 0xb0, 18, 0, 1, 0xc1, 0, 0, 0xff, 0xff, 0xf0, 0, 0x1b, 0xe1, 0, 0xf0, 0,
        ];
        let sum = crc(&pmt[1..]);
        pmt.extend(sum.to_be_bytes());
        // klatka z PTS i DTS; DTS = 90000
        let pes = [
            0, 0, 1, 0xe0, 0, 0, 0x80, 0xc0, 10, 0x31, 0, 5, 0xbf, 0x21, 0x11, 0, 5, 0xbf, 0x21,
        ];
        let seg = [packet(0x20, 0x10, &pmt), packet(0x100, 0x15, &pes)].concat();
        let mut clock = Clock::default();
        let first = clock.add(&seg);
        assert_eq!(first.len(), 3 * TS);
        assert_eq!(&first[13..15], &[0xe1, 0x00], "PCR szukany na 0x100");
        assert_eq!(crc(&first[5..5 + 21]), 0, "suma tabeli");
        let pcr = |k: &[u8]| u64::from_be_bytes([0, 0, k[6], k[7], k[8], k[9], k[10], k[11]]) >> 15;
        assert_eq!((first[TS + 3], pcr(&first[TS..])), (0x24, 0));
        let next = clock.add(&seg);
        assert_eq!(pcr(&next[TS..]), 90_000);
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "talks to youtube"]
    async fn live_song_from_pieces() {
        use crate::player;
        for id in ["kJQP7kiw5Fk", "OPf0YbXqDm0"] {
            for low in [false, true] {
                let t = std::time::Instant::now();
                let a = player::fresh_hls(id, low).await.expect("lista kawałków");
                let song = open(&a.url, &a.user_agent).await.expect("pierwszy kawałek");
                let ready = t.elapsed().as_millis();
                let mut st = Box::pin(song.clone().stream(id.into(), 0, song.total() - 1));
                let mut all = Vec::new();
                while let Some(c) = st.next().await {
                    all.extend(c.unwrap());
                }
                assert_eq!(all.len() as u64, song.total());
                let took = t.elapsed().as_millis();
                let to =
                    std::env::temp_dir().join(format!("zenith-hls-{}.mka", std::process::id()));
                std::fs::write(&to, &all).unwrap();
                let mut file = crate::native_audio::FileDecoder::open(&to).unwrap();
                let (mut n, mut loud) = (0, 0f32);
                while let Some(p) = file.next_packet().unwrap() {
                    n += p.len() / 2;
                    loud = p.iter().fold(loud, |m, v| m.max(v.abs()));
                }
                let _ = std::fs::remove_file(&to);
                let heard = n as f64 / file.sample_rate() as f64;
                let want = secs(&a.url).unwrap();
                println!(
                    "{id} low={low}: ready {ready} ms, all {} KB in {took} ms",
                    all.len() / 1024
                );
                println!(
                    "{heard:.2} of {want} s at {} Hz, peak {loud:.2}",
                    file.sample_rate()
                );
                assert!((heard - want).abs() < 0.2 && loud > 0.3);
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "talks to youtube"]
    async fn live_video_from_pieces() {
        let id = "kJQP7kiw5Fk";
        crate::player::fetch_video(id, 360, true, false).await;
        let m = crate::player::video_manifest(id, false).expect("manifest");
        let to = std::env::temp_dir().join(format!("zenith-hls-{}.mp4", std::process::id()));
        let t = std::time::Instant::now();
        let got = save_video(&m.url, &m.user_agent, 360, &to).await;
        let size = std::fs::metadata(&to).map(|m| m.len()).unwrap_or(0);
        println!(
            "{got:?} {} KB in {} ms",
            size / 1024,
            t.elapsed().as_millis()
        );
        let _ = std::fs::remove_file(&to);
        assert_eq!(got, Ok(true));
        assert!(size > 1_000_000);
    }
}
