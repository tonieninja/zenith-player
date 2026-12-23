//! Odbiorniki sterowane zapytaniami (DLNA, AirPlay, FCast): jedna pętla sesji pod komendy i stan Chromecasta.

pub mod airplay;
pub mod dlna;
pub mod fcast;
pub mod hap;
pub mod share;

use crate::cast::{Cmd, Device, Emit, Status};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

const POLL_EVERY: Duration = Duration::from_secs(1);
const EMIT_EVERY: Duration = Duration::from_secs(5);
// odbiornik, który po wczytaniu nie ruszył przez tyle czasu, nie zagra już tego adresu
const START_TIMEOUT: Duration = Duration::from_secs(30);
// stan sprawdzamy co sekundę, więc ostatnia znana pozycja przed zatrzymaniem bywa sekundę lub dwie przed końcem
const END_SLACK: f64 = 5.0;
// UxPlay przy przewijaniu i chwilowym braku pozycji odpowiada pustym ciałem, które wygląda jak zatrzymanie
const STOP_GRACE: Duration = Duration::from_secs(4);
const MAX_FAILS: u32 = 5;
const MAX_BODY: usize = 512 * 1024;

/// mDNS nie mówi, kto wysłał rekord, więc obcy w sieci mógłby skierować nas na usługi tego komputera.
pub(crate) fn device_ip(ip: std::net::Ipv4Addr) -> bool {
    !(ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast())
}

pub struct Media {
    pub url: String,
    pub mime: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: String,
}

impl Media {
    // ten sam opis, który dostaje Chromecast, więc cast_load nie wie, do czego wysyła
    fn of(v: &Value) -> Media {
        let s = |p: &str| {
            v.pointer(p)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        Media {
            url: s("/contentId"),
            mime: s("/contentType"),
            title: s("/metadata/title"),
            artist: s("/metadata/artist"),
            album: s("/metadata/albumName"),
            cover: s("/metadata/images/0/url"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Playing,
    Paused,
    Buffering,
    Stopped,
}

#[derive(Debug)]
pub struct Poll {
    pub state: State,
    pub time: Option<f64>,
    pub duration: Option<f64>,
    pub volume: Option<f64>,
    pub muted: Option<bool>,
}

pub trait Renderer {
    /// Błąd wczytania zaczyna się od „LOAD_FAILED”, gdy warto spróbować jeszcze raz ze świeżym adresem.
    fn load(&mut self, m: &Media, autoplay: bool) -> Result<(), String>;
    fn play(&mut self) -> Result<(), String>;
    fn pause(&mut self) -> Result<(), String>;
    fn seek(&mut self, t: f64) -> Result<(), String>;
    fn volume(&mut self, level: f64) -> Result<(), String>;
    fn mute(&mut self, on: bool) -> Result<(), String>;
    fn poll(&mut self) -> Result<Poll, String>;
    fn stop(&mut self);
}

#[derive(Default)]
struct Now {
    loaded: bool,
    started: bool,
    seek_to: Option<f64>,
    since: Option<Instant>,
    stopped_since: Option<Instant>,
}

impl Now {
    fn loaded(start: f64, autoplay: bool) -> Now {
        Now {
            loaded: true,
            started: false,
            // pozycja przy wczytaniu działa różnie na różnych odbiornikach, a przewinięcie po starcie wszędzie
            seek_to: (start > 1.0).then_some(start),
            since: autoplay.then(Instant::now),
            stopped_since: None,
        }
    }
}

// zwraca pozycję do przewinięcia, gdy odbiornik właśnie zaczął grać utwór wczytany od środka
fn apply(st: &mut Status, n: &mut Now, p: &Poll, at: Instant) -> Option<f64> {
    if let Some(v) = p.volume {
        st.volume = v;
    }
    if let Some(m) = p.muted {
        st.muted = m;
    }
    if !n.loaded {
        return None;
    }
    if p.state == State::Stopped {
        if n.started {
            // bez długości utworu zatrzymanie traktujemy jak koniec, żeby kolejka nie stanęła
            let end = st.duration <= 0.0 || st.time >= st.duration - END_SLACK;
            let since = *n.stopped_since.get_or_insert(at);
            if !end && at.duration_since(since) < STOP_GRACE {
                return None;
            }
            st.player = "IDLE".into();
            st.idle = if end { "FINISHED" } else { "CANCELLED" }.into();
            n.loaded = false;
        } else if n
            .since
            .is_some_and(|s| at.duration_since(s) > START_TIMEOUT)
        {
            st.player = "IDLE".into();
            st.idle = "ERROR".into();
            n.loaded = false;
        }
        return None;
    }
    n.stopped_since = None;
    n.started = true;
    st.player = match p.state {
        State::Playing => "PLAYING",
        State::Paused => "PAUSED",
        _ => "BUFFERING",
    }
    .into();
    st.idle.clear();
    if let Some(t) = p.time {
        st.time = t;
    }
    if let Some(d) = p.duration.filter(|d| *d > 0.0) {
        st.duration = d;
    }
    if p.state == State::Playing {
        n.seek_to.take()
    } else {
        None
    }
}

fn media_cmd<R: Renderer>(r: &mut R, n: &mut Now, v: &Value) -> Result<(), String> {
    match v["type"].as_str() {
        Some("PLAY") => {
            if n.loaded && !n.started {
                n.since.get_or_insert_with(Instant::now);
            }
            r.play()
        }
        Some("PAUSE") => r.pause(),
        Some("SEEK") => {
            let t = v["currentTime"].as_f64().unwrap_or(0.0).max(0.0);
            if n.loaded && !n.started {
                n.seek_to = Some(t);
                Ok(())
            } else {
                r.seek(t)
            }
        }
        _ => Ok(()),
    }
}

fn finish(st: &mut Status, emit: &Emit, error: Option<String>) {
    st.conn = "closed";
    st.error = error.unwrap_or_default();
    emit(st);
}

pub fn run<R: Renderer>(
    dev: Device,
    session: u64,
    rx: Receiver<Cmd>,
    emit: Emit,
    open: fn(&Device) -> Result<R, String>,
) {
    let mut st = Status {
        session,
        conn: "connecting",
        device: dev.name.clone(),
        volume: 1.0,
        ..Status::default()
    };
    emit(&st);
    let mut r = match open(&dev) {
        Ok(r) => r,
        Err(e) => return finish(&mut st, &emit, Some(e)),
    };
    if let Ok(p) = r.poll() {
        apply(&mut st, &mut Now::default(), &p, Instant::now());
    }
    st.conn = "connected";
    emit(&st);
    let mut n = Now::default();
    let mut fails = 0u32;
    let mut poll_at = Instant::now() + POLL_EVERY;
    let mut emitted = Instant::now();
    loop {
        let before = (
            st.player.clone(),
            st.idle.clone(),
            st.conn,
            st.volume,
            st.muted,
            st.duration,
        );
        match rx.recv_timeout(poll_at.saturating_duration_since(Instant::now())) {
            Ok(Cmd::Close) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(Cmd::Load {
                media,
                start,
                autoplay,
                reply,
            }) => {
                let res = r.load(&Media::of(&media), autoplay);
                if res.is_ok() {
                    n = Now::loaded(start, autoplay);
                    st.player = if autoplay { "BUFFERING" } else { "PAUSED" }.into();
                    st.idle.clear();
                    st.time = start;
                    st.duration = 0.0;
                    emit(&st);
                    emitted = Instant::now();
                }
                let _ = reply.send(res.map(|_| st.clone()));
                poll_at = Instant::now() + POLL_EVERY;
                continue;
            }
            Ok(Cmd::Media(v)) => {
                if let Err(e) = media_cmd(&mut r, &mut n, &v) {
                    crate::diag::warn(format!("[Zenith] renderer command failed: {e}"));
                }
                poll_at = Instant::now() + Duration::from_millis(300);
            }
            Ok(Cmd::Volume(v)) => {
                if let Some(l) = v["level"].as_f64() {
                    if r.volume(l).is_ok() {
                        st.volume = l;
                    }
                }
                if let Some(m) = v["muted"].as_bool() {
                    if r.mute(m).is_ok() {
                        st.muted = m;
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                poll_at = Instant::now() + POLL_EVERY;
                match r.poll() {
                    Ok(p) => {
                        fails = 0;
                        st.conn = "connected";
                        if let Some(t) = apply(&mut st, &mut n, &p, Instant::now()) {
                            let _ = r.seek(t);
                        }
                    }
                    Err(e) => {
                        fails += 1;
                        if fails >= MAX_FAILS {
                            return finish(&mut st, &emit, Some(e));
                        }
                        st.conn = "reconnecting";
                    }
                }
            }
        }
        let after = (
            st.player.clone(),
            st.idle.clone(),
            st.conn,
            st.volume,
            st.muted,
            st.duration,
        );
        // okno liczy pozycję samo od ostatniego zgłoszenia, więc co sekundę wystarczy zmiana stanu
        if after != before || (st.player == "PLAYING" && emitted.elapsed() >= EMIT_EVERY) {
            emit(&st);
            emitted = Instant::now();
        }
    }
    r.stop();
    finish(&mut st, &emit, None);
}

/// HTTP/1.1 z jednym trwałym połączeniem: Apple TV kończy odtwarzanie, gdy zamkniemy połączenie z /play.
pub struct Http {
    addr: SocketAddr,
    host: String,
    wait: Duration,
    conn: Option<BufReader<TcpStream>>,
}

pub struct Reply {
    pub code: u16,
    pub body: Vec<u8>,
}

impl Http {
    /// Samo połączenie, gdy dalej rozmowa idzie już szyfrem.
    fn into_tcp(self) -> Result<TcpStream, String> {
        self.conn
            .map(BufReader::into_inner)
            .ok_or("connection closed".into())
    }

    pub fn new(host: &str, port: u16, wait: Duration) -> Result<Http, String> {
        let ip: IpAddr = host.parse().map_err(|_| "bad host".to_string())?;
        let addr = SocketAddr::new(ip, port);
        Ok(Http {
            addr,
            host: addr.to_string(),
            wait,
            conn: None,
        })
    }

    pub fn send(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<Reply, String> {
        // odbiornik mógł zamknąć bezczynne połączenie; wtedy jedna próba na świeżym
        let reused = self.conn.is_some();
        match self.once(method, path, headers, body) {
            Err(_) if reused => self.once(method, path, headers, body),
            r => r,
        }
    }

    fn once(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<Reply, String> {
        let mut c = match self.conn.take() {
            Some(c) => c,
            None => {
                let s = TcpStream::connect_timeout(&self.addr, Duration::from_secs(4))
                    .map_err(|e| e.to_string())?;
                let _ = s.set_read_timeout(Some(self.wait));
                let _ = s.set_write_timeout(Some(Duration::from_secs(4)));
                let _ = s.set_nodelay(true);
                BufReader::new(s)
            }
        };
        let mut head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nContent-Length: {}\r\n",
            self.host,
            body.len()
        );
        for (k, v) in headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str("\r\n");
        let w = c.get_mut();
        w.write_all(head.as_bytes())
            .and_then(|_| w.write_all(body))
            .map_err(|e| e.to_string())?;
        let (reply, keep) = read_reply(&mut c, false)?;
        if keep {
            self.conn = Some(c);
        }
        Ok(reply)
    }
}

fn line(c: &mut impl BufRead) -> Result<String, String> {
    let mut s = String::new();
    let n = c.take(8192).read_line(&mut s).map_err(|e| e.to_string())?;
    if n == 0 {
        return Err("connection closed".into());
    }
    Ok(s.trim_end_matches(['\r', '\n']).to_string())
}

fn read_chunked(c: &mut impl BufRead) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let l = line(c)?;
        let size = l.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size, 16).map_err(|_| "bad chunk".to_string())?;
        if size == 0 {
            while !line(c)?.is_empty() {}
            return Ok(out);
        }
        // odejmowanie, bo suma z rozmiarem FFFFFFFFFFFFFFFF przekręca licznik i przechodzi przez limit
        if size > MAX_BODY - out.len() {
            return Err("reply too large".into());
        }
        let at = out.len();
        out.resize(at + size, 0);
        c.read_exact(&mut out[at..]).map_err(|e| e.to_string())?;
        line(c)?;
    }
}

// (odpowiedź, czy połączenie zostaje otwarte); przy `lasting` brak długości to puste ciało, a nie czytanie do końca
fn read_reply(c: &mut impl BufRead, lasting: bool) -> Result<(Reply, bool), String> {
    loop {
        let status = line(c)?;
        let mut parts = status.split_whitespace();
        let version = parts.next().unwrap_or("");
        let code: u16 = parts
            .next()
            .and_then(|c| c.parse().ok())
            .ok_or_else(|| "bad reply".to_string())?;
        let (mut len, mut chunked) = (None, false);
        let mut keep = version.eq_ignore_ascii_case("HTTP/1.1");
        for _ in 0..100 {
            let l = line(c)?;
            if l.is_empty() {
                break;
            }
            let Some((k, v)) = l.split_once(':') else {
                continue;
            };
            let v = v.trim();
            match k.trim().to_ascii_lowercase().as_str() {
                "content-length" => len = v.parse::<usize>().ok(),
                "transfer-encoding" => chunked = v.eq_ignore_ascii_case("chunked"),
                "connection" if v.eq_ignore_ascii_case("close") => keep = false,
                "connection" if v.eq_ignore_ascii_case("keep-alive") => keep = true,
                _ => {}
            }
        }
        if code == 100 {
            continue;
        }
        let body = if chunked {
            read_chunked(c)?
        } else if let Some(n) = len {
            if n > MAX_BODY {
                return Err("reply too large".into());
            }
            let mut b = vec![0; n];
            c.read_exact(&mut b).map_err(|e| e.to_string())?;
            b
        } else if code == 204 || code == 304 || lasting {
            Vec::new()
        } else {
            keep = false;
            let mut b = Vec::new();
            c.take(MAX_BODY as u64 + 1)
                .read_to_end(&mut b)
                .map_err(|e| e.to_string())?;
            if b.len() > MAX_BODY {
                return Err("reply too large".into());
            }
            b
        };
        return Ok((Reply { code, body }, keep));
    }
}

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            c => o.push(c),
        }
    }
    o
}

pub fn unesc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        o.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|e| *e <= 10) else {
            o.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .or_else(|| ent.strip_prefix("#X"))
                .map(|h| u32::from_str_radix(h, 16))
                .or_else(|| ent.strip_prefix('#').map(str::parse::<u32>))
                .and_then(Result::ok)
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                o.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                o.push('&');
                rest = &rest[1..];
            }
        }
    }
    o.push_str(rest);
    o
}

// odbiorniki różnie nazywają prefiksy przestrzeni nazw, więc liczy się tylko nazwa lokalna; bez zagnieżdżeń
pub fn xml_blocks<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(lt) = xml[i..].find('<').map(|p| p + i) {
        let tag_end = match xml[lt..].find('>') {
            Some(p) => lt + p,
            None => break,
        };
        let tag = &xml[lt + 1..tag_end];
        i = tag_end + 1;
        let local = tag
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        let local = local.rsplit(':').next().unwrap_or("");
        if tag.starts_with(['/', '?', '!']) || local != name {
            continue;
        }
        if tag.ends_with('/') {
            out.push("");
            continue;
        }
        let mut j = i;
        let close = loop {
            let Some(p) = xml[j..].find("</").map(|p| p + j) else {
                break None;
            };
            let Some(e) = xml[p..].find('>').map(|e| p + e) else {
                break None;
            };
            let cname = xml[p + 2..e].trim();
            if cname.rsplit(':').next() == Some(name) {
                break Some((p, e));
            }
            j = e + 1;
        };
        let Some((p, e)) = close else {
            break;
        };
        out.push(&xml[i..p]);
        i = e + 1;
    }
    out
}

pub fn xml_text(xml: &str, name: &str) -> Option<String> {
    xml_blocks(xml, name).first().map(|t| unesc(t.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn mdns_cannot_point_at_this_computer() {
        for bad in [
            "127.0.0.1",
            "127.8.8.8",
            "0.0.0.0",
            "224.0.0.251",
            "255.255.255.255",
        ] {
            assert!(!device_ip(bad.parse().unwrap()), "{bad}");
        }
        assert!(device_ip("192.168.1.20".parse().unwrap()));
        assert!(device_ip("169.254.10.2".parse().unwrap()));
    }

    fn poll(state: State, time: f64, duration: f64) -> Poll {
        Poll {
            state,
            time: Some(time),
            duration: Some(duration),
            volume: None,
            muted: None,
        }
    }

    #[test]
    fn a_stop_near_the_end_finishes_the_song_and_one_in_the_middle_cancels_it() {
        let t0 = Instant::now();
        let mut st = Status::default();
        let mut n = Now::loaded(0.0, true);
        // zatrzymanie przed pierwszym graniem to jeszcze wczytywanie
        apply(&mut st, &mut n, &poll(State::Stopped, 0.0, 0.0), t0);
        assert!(n.loaded && st.idle.is_empty());
        apply(&mut st, &mut n, &poll(State::Playing, 198.6, 200.0), t0);
        assert_eq!(st.player, "PLAYING");
        apply(&mut st, &mut n, &poll(State::Stopped, 0.0, 0.0), t0);
        assert_eq!((st.player.as_str(), st.idle.as_str()), ("IDLE", "FINISHED"));
        assert!(!n.loaded);

        let mut st = Status::default();
        let mut n = Now::loaded(0.0, true);
        apply(&mut st, &mut n, &poll(State::Playing, 60.0, 200.0), t0);
        apply(&mut st, &mut n, &poll(State::Stopped, 60.0, 200.0), t0);
        // chwilowe zatrzymanie w środku utworu jeszcze go nie kończy
        assert!(n.loaded && st.idle.is_empty());
        let t1 = t0 + Duration::from_secs(2);
        apply(&mut st, &mut n, &poll(State::Playing, 62.0, 200.0), t1);
        apply(&mut st, &mut n, &poll(State::Stopped, 62.0, 200.0), t1);
        apply(
            &mut st,
            &mut n,
            &poll(State::Stopped, 62.0, 200.0),
            t1 + STOP_GRACE / 2,
        );
        assert!(n.loaded && st.idle.is_empty());
        apply(
            &mut st,
            &mut n,
            &poll(State::Stopped, 62.0, 200.0),
            t1 + STOP_GRACE,
        );
        assert_eq!(st.idle, "CANCELLED");
    }

    #[test]
    fn a_song_that_never_starts_ends_with_an_error_but_a_paused_load_waits() {
        let t0 = Instant::now();
        let late = t0 + START_TIMEOUT + Duration::from_secs(1);
        let mut st = Status::default();
        let mut n = Now::loaded(0.0, true);
        apply(&mut st, &mut n, &poll(State::Stopped, 0.0, 0.0), late);
        assert_eq!(st.idle, "ERROR");

        let mut st = Status::default();
        let mut n = Now::loaded(0.0, false);
        apply(&mut st, &mut n, &poll(State::Stopped, 0.0, 0.0), late);
        assert!(st.idle.is_empty() && n.loaded);
    }

    #[test]
    fn the_start_position_is_applied_once_when_playback_begins() {
        let t0 = Instant::now();
        let mut st = Status::default();
        let mut n = Now::loaded(42.0, true);
        assert_eq!(
            apply(&mut st, &mut n, &poll(State::Buffering, 0.0, 0.0), t0),
            None
        );
        assert_eq!(
            apply(&mut st, &mut n, &poll(State::Playing, 0.5, 200.0), t0),
            Some(42.0)
        );
        assert_eq!(
            apply(&mut st, &mut n, &poll(State::Playing, 43.0, 200.0), t0),
            None
        );
    }

    #[test]
    fn replies_with_length_chunks_and_close_are_read_whole() {
        let raw = "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhelloHTTP/1.1 500 Err\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2;x=1\r\nde\r\n0\r\n\r\nHTTP/1.0 200 OK\r\n\r\nrest";
        let mut c = Cursor::new(raw.as_bytes());
        let (a, keep) = read_reply(&mut c, false).unwrap();
        assert_eq!(
            (a.code, a.body.as_slice(), keep),
            (200, &b"hello"[..], true)
        );
        let (b, _) = read_reply(&mut c, false).unwrap();
        assert_eq!((b.code, b.body.as_slice()), (500, &b"abcde"[..]));
        let (d, keep) = read_reply(&mut c, false).unwrap();
        assert_eq!((d.body.as_slice(), keep), (&b"rest"[..], false));
        assert!(read_reply(&mut c, false).is_err());
    }

    #[test]
    fn oversized_replies_are_refused() {
        let raw = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY + 1
        );
        assert!(read_reply(&mut Cursor::new(raw.as_bytes()), false).is_err());
        let raw = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\nFFFFFFFFFFFFFFFF\r\nx";
        assert!(read_reply(&mut Cursor::new(raw.as_bytes()), false).is_err());
    }

    #[test]
    fn the_connection_is_kept_between_requests() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            for i in 0..2 {
                let mut req = String::new();
                while line(&mut r).unwrap() != "" {
                    req.push('.');
                }
                let body = format!("r{i}");
                write!(w, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{body}").unwrap();
            }
        });
        let mut h = Http::new("127.0.0.1", port, Duration::from_secs(5)).unwrap();
        assert_eq!(h.send("GET", "/a", &[], b"").unwrap().body, b"r0");
        assert_eq!(h.send("GET", "/b", &[], b"").unwrap().body, b"r1");
        server.join().unwrap();
    }

    #[test]
    fn xml_elements_are_found_by_local_name() {
        let x = r#"<?xml version="1.0"?><s:Envelope><s:Body><u:R xmlns:u="x"><A>1 &amp; 2</A><B/><A>second</A><Ab>no</Ab></u:R></s:Body></s:Envelope>"#;
        assert_eq!(xml_text(x, "A").as_deref(), Some("1 & 2"));
        assert_eq!(xml_blocks(x, "A"), vec!["1 &amp; 2", "second"]);
        assert_eq!(xml_text(x, "B").as_deref(), Some(""));
        assert_eq!(xml_text(x, "C"), None);
        assert_eq!(xml_text("<a><b>x", "b"), None);
    }

    #[test]
    fn entities_round_trip() {
        let s = r#"Tom & "Jerry" <3 'x'"#;
        assert_eq!(unesc(&esc(s)), s);
        assert_eq!(unesc("&#233;&#xE9;&bogus; & a"), "éé&bogus; & a");
    }
}
