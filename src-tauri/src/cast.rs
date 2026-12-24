use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::renderer;

const NS_CONN: &str = "urn:x-cast:com.google.cast.tp.connection";
const NS_BEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const NS_RECV: &str = "urn:x-cast:com.google.cast.receiver";
const NS_MEDIA: &str = "urn:x-cast:com.google.cast.media";
const APP_ID: &str = "CC1AD845";
const ME: &str = "sender-0";
const PLATFORM: &str = "receiver-0";
const TICK: Duration = Duration::from_millis(50);
const PING_EVERY: Duration = Duration::from_secs(5);
const POLL_EVERY: Duration = Duration::from_secs(5);
const DEAD_AFTER: Duration = Duration::from_secs(16);
const LOAD_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    // "chromecast", "dlna", "airplay" albo "fcast"; ten sam telewizor bywa na liście pod każdym z nich
    #[serde(default)]
    pub kind: String,
    #[serde(default, skip_serializing)]
    pub path: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Status {
    pub session: u64,
    pub conn: &'static str,
    pub device: String,
    pub player: String,
    pub idle: String,
    pub time: f64,
    pub duration: f64,
    pub volume: f64,
    pub muted: bool,
    pub error: String,
}

pub(crate) type Emit = Arc<dyn Fn(&Status) + Send + Sync>;
type Reply = tokio::sync::oneshot::Sender<Result<Status, String>>;

pub enum Cmd {
    Load {
        media: Value,
        start: f64,
        autoplay: bool,
        reply: Reply,
    },
    Media(Value),
    Volume(Value),
    Close,
}

pub(crate) fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

pub(crate) fn get_varint(b: &[u8], i: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *b.get(*i)?;
        *i += 1;
        v |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(v);
        }
    }
    None
}

// wersja=1, nadawca=2, odbiorca=3, przestrzeń=4, typ=5 (0 = tekst), tekst=6
fn encode(src: &str, dst: &str, ns: &str, payload: &str) -> Vec<u8> {
    let mut m = vec![0x08, 0x00];
    for (tag, s) in [(0x12, src), (0x1a, dst), (0x22, ns)] {
        m.push(tag);
        put_varint(&mut m, s.len() as u64);
        m.extend_from_slice(s.as_bytes());
    }
    m.extend_from_slice(&[0x28, 0x00, 0x32]);
    put_varint(&mut m, payload.len() as u64);
    m.extend_from_slice(payload.as_bytes());
    let mut frame = (m.len() as u32).to_be_bytes().to_vec();
    frame.extend(m);
    frame
}

#[derive(Default, Debug, PartialEq)]
pub(crate) struct Msg {
    src: String,
    ns: String,
    payload: String,
}

pub(crate) fn decode(b: &[u8]) -> Option<Msg> {
    let mut m = Msg::default();
    let mut i = 0;
    while i < b.len() {
        let key = get_varint(b, &mut i)?;
        match key & 7 {
            0 => {
                get_varint(b, &mut i)?;
            }
            2 => {
                let len = usize::try_from(get_varint(b, &mut i)?).ok()?;
                let v = b.get(i..i.checked_add(len)?)?;
                i += len;
                let text = || String::from_utf8_lossy(v).into_owned();
                match key >> 3 {
                    2 => m.src = text(),
                    4 => m.ns = text(),
                    6 => m.payload = text(),
                    _ => {}
                }
            }
            _ => return None,
        }
    }
    Some(m)
}

// odbiornik ogranicza wiadomość do 64 KiB, więc większa długość znaczy rozjechany strumień
fn take_frames(buf: &mut Vec<u8>) -> Result<Vec<Vec<u8>>, String> {
    let mut out = Vec::new();
    while buf.len() >= 4 {
        let len = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
        if len > 1 << 20 {
            return Err("corrupt frame".into());
        }
        if buf.len() < 4 + len {
            break;
        }
        out.push(buf[4..4 + len].to_vec());
        buf.drain(..4 + len);
    }
    Ok(out)
}

// Chromecast ma certyfikat podpisany przez Google tylko dla aplikacji Google; protokół wymaga go nie sprawdzać
#[derive(Debug)]
struct AnyCert;

impl rustls::client::danger::ServerCertVerifier for AnyCert {
    fn verify_server_cert(
        &self,
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

// Chromecast w sieci domowej nie zna szyfrów postkwantowych, a aws-lc-rs wymaga NASM przy każdym budowaniu
#[allow(deprecated)]
pub(crate) fn provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

type Tls = rustls::StreamOwned<rustls::ClientConnection, TcpStream>;

struct Link {
    tls: Tls,
    buf: Vec<u8>,
    last_rx: Instant,
}

impl Link {
    fn open(host: &str, port: u16) -> Result<Link, String> {
        let ip: IpAddr = host.parse().map_err(|_| format!("bad host {host}"))?;
        let err = |e: std::io::Error| e.to_string();
        let sock = TcpStream::connect_timeout(&SocketAddr::new(ip, port), Duration::from_secs(5))
            .map_err(err)?;
        let _ = sock.set_nodelay(true);
        sock.set_read_timeout(Some(Duration::from_secs(5)))
            .map_err(err)?;
        sock.set_write_timeout(Some(Duration::from_secs(5)))
            .map_err(err)?;
        let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(provider()))
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AnyCert))
            .with_no_client_auth();
        let conn =
            rustls::ClientConnection::new(Arc::new(cfg), ip.into()).map_err(|e| e.to_string())?;
        let mut tls = rustls::StreamOwned::new(conn, sock);
        while tls.conn.is_handshaking() {
            tls.conn.complete_io(&mut tls.sock).map_err(err)?;
        }
        tls.sock.set_read_timeout(Some(TICK)).map_err(err)?;
        Ok(Link {
            tls,
            buf: Vec::new(),
            last_rx: Instant::now(),
        })
    }

    fn send(&mut self, dst: &str, ns: &str, payload: &Value) -> Result<(), String> {
        let frame = encode(ME, dst, ns, &payload.to_string());
        self.tls
            .write_all(&frame)
            .and_then(|_| self.tls.flush())
            .map_err(|e| e.to_string())
    }

    // czeka najwyżej TICK, bo ta sama pętla obsługuje komendy z okna
    fn recv(&mut self) -> Result<Vec<Msg>, String> {
        let mut chunk = [0u8; 16384];
        match self.tls.read(&mut chunk) {
            Ok(0) => return Err("closed by device".into()),
            Ok(n) => {
                self.buf.extend_from_slice(&chunk[..n]);
                self.last_rx = Instant::now();
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => return Err(e.to_string()),
        }
        Ok(take_frames(&mut self.buf)?
            .iter()
            .filter_map(|f| decode(f))
            .collect())
    }
}

struct Pending {
    media: Value,
    start: f64,
    autoplay: bool,
    reply: Reply,
}

enum Flow {
    Close,
    Ended,
    Lost(String),
}

struct Session {
    emit: Emit,
    status: Status,
    req: u64,
    app: Option<(String, String)>,
    joined: bool,
    media_id: Option<i64>,
    // kiedy poszedł LAUNCH: odbiornik może go przemilczeć, a bez terminu ładowanie wisiałoby bez końca
    launching: Option<Instant>,
    pending: Option<Pending>,
    waiting: Option<(u64, Reply, Instant)>,
    // pauza albo wznowienie wciśnięte w trakcie wczytywania; odbiornik nie ma jeszcze czego zatrzymać
    later: Option<Value>,
    poll_at: Instant,
}

impl Session {
    fn next(&mut self) -> u64 {
        self.req += 1;
        self.req
    }

    fn emit(&self) {
        (self.emit)(&self.status);
    }

    fn set_conn(&mut self, conn: &'static str) {
        if self.status.conn != conn {
            self.status.conn = conn;
            self.emit();
        }
    }

    fn fail_load(&mut self, why: &str) {
        if let Some(p) = self.pending.take() {
            let _ = p.reply.send(Err(why.to_string()));
        }
        if let Some((_, r, _)) = self.waiting.take() {
            let _ = r.send(Err(why.to_string()));
        }
    }

    fn finish(&mut self, error: Option<String>) {
        self.fail_load("cast closed");
        self.status.conn = "closed";
        self.status.error = error.unwrap_or_default();
        self.emit();
    }

    fn expire(&mut self) {
        if self.launching.is_some_and(|t| t.elapsed() > LOAD_TIMEOUT) {
            self.launching = None;
            if let Some(p) = self.pending.take() {
                let _ = p.reply.send(Err("launch timed out".into()));
            }
        }
        if self
            .waiting
            .as_ref()
            .is_some_and(|w| w.2.elapsed() > LOAD_TIMEOUT)
        {
            self.fail_load("load timed out");
        }
    }

    fn load(&mut self, link: &mut Link, p: Pending) -> Result<(), String> {
        let Some((tid, sid)) = self.app.clone().filter(|_| self.joined) else {
            if self.launching.is_none() {
                self.launching = Some(Instant::now());
                let id = self.next();
                link.send(
                    PLATFORM,
                    NS_RECV,
                    &json!({"type": "LAUNCH", "appId": APP_ID, "requestId": id}),
                )?;
            }
            if let Some(old) = self.pending.replace(p) {
                let _ = old.reply.send(Err("superseded".into()));
            }
            return Ok(());
        };
        let id = self.next();
        link.send(
            &tid,
            NS_MEDIA,
            &json!({
                "type": "LOAD", "requestId": id, "sessionId": sid, "media": p.media,
                "autoplay": p.autoplay, "currentTime": p.start
            }),
        )?;
        // stara sesja multimediów kończy się wtedy jako INTERRUPTED; do odpowiedzi nic jej nie zgłaszamy
        self.media_id = None;
        if let Some((_, old, _)) = self.waiting.replace((id, p.reply, Instant::now())) {
            let _ = old.send(Err("superseded".into()));
        }
        Ok(())
    }

    fn command(&mut self, link: &mut Link, cmd: Cmd) -> Result<(), String> {
        match cmd {
            Cmd::Load {
                media,
                start,
                autoplay,
                reply,
            } => {
                self.later = None;
                let p = Pending {
                    media,
                    start,
                    autoplay,
                    reply,
                };
                self.load(link, p)
            }
            Cmd::Media(mut v) => {
                let (Some((tid, _)), Some(mid)) = (self.app.clone(), self.media_id) else {
                    if matches!(v["type"].as_str(), Some("PLAY" | "PAUSE")) {
                        self.later = Some(v);
                    }
                    return Ok(());
                };
                v["requestId"] = json!(self.next());
                v["mediaSessionId"] = json!(mid);
                link.send(&tid, NS_MEDIA, &v)
            }
            Cmd::Volume(vol) => {
                self.poll_at = Instant::now() + Duration::from_secs(1);
                let id = self.next();
                link.send(
                    PLATFORM,
                    NS_RECV,
                    &json!({"type": "SET_VOLUME", "requestId": id, "volume": vol}),
                )
            }
            Cmd::Close => Ok(()),
        }
    }

    fn receiver_status(&mut self, link: &mut Link, st: &Value) -> Result<Option<Flow>, String> {
        if let Some(l) = st["volume"]["level"].as_f64() {
            self.status.volume = l;
        }
        if let Some(m) = st["volume"]["muted"].as_bool() {
            self.status.muted = m;
        }
        let ours = st["applications"]
            .as_array()
            .and_then(|a| a.iter().find(|x| x["appId"] == APP_ID))
            .and_then(|x| {
                Some((
                    x["transportId"].as_str()?.to_string(),
                    x["sessionId"].as_str()?.to_string(),
                ))
            });
        match ours {
            Some(app) => {
                if self.app.as_ref() != Some(&app) || !self.joined {
                    link.send(&app.0, NS_CONN, &json!({"type": "CONNECT"}))?;
                    if self.app.as_ref() != Some(&app) {
                        self.media_id = None;
                    }
                    self.app = Some(app.clone());
                    self.joined = true;
                    self.launching = None;
                    let id = self.next();
                    link.send(
                        &app.0,
                        NS_MEDIA,
                        &json!({"type": "GET_STATUS", "requestId": id}),
                    )?;
                }
                if let Some(p) = self.pending.take() {
                    self.load(link, p)?;
                }
            }
            // aplikację zamknięto pilotem albo przejęła ją inna; YouTube Music kończy wtedy przesyłanie
            None if self.app.is_some() && self.launching.is_none() => return Ok(Some(Flow::Ended)),
            None => {}
        }
        self.emit();
        Ok(None)
    }

    fn media_status(&mut self, v: &Value) {
        let req = v["requestId"].as_u64().unwrap_or(0);
        if let Some((id, _, _)) = &self.waiting {
            if req != *id {
                return;
            }
        }
        let first = v["status"].as_array().and_then(|a| a.first());
        if let Some(st) = first {
            let sid = st["mediaSessionId"].as_i64();
            if self.media_id.is_none() {
                self.media_id = sid;
            } else if sid != self.media_id {
                return;
            }
            if let Some(p) = st["playerState"].as_str() {
                self.status.player = p.to_string();
            }
            self.status.idle = st["idleReason"].as_str().unwrap_or("").to_string();
            if let Some(t) = st["currentTime"].as_f64() {
                self.status.time = t;
            }
            if let Some(d) = st["media"]["duration"].as_f64() {
                self.status.duration = d;
            }
        } else if self.waiting.is_none() {
            self.media_id = None;
            self.status.player = "IDLE".into();
        }
        if let Some((_, reply, _)) = self.waiting.take() {
            let _ = reply.send(if first.is_some() {
                Ok(self.status.clone())
            } else {
                Err("load failed".into())
            });
        }
        self.emit();
    }

    fn handle(&mut self, link: &mut Link, m: Msg) -> Result<Option<Flow>, String> {
        let v: Value = serde_json::from_str(&m.payload).unwrap_or(Value::Null);
        let kind = v["type"].as_str().unwrap_or("");
        match (m.ns.as_str(), kind) {
            (NS_BEAT, "PING") => link.send(&m.src, NS_BEAT, &json!({"type": "PONG"}))?,
            (NS_CONN, "CLOSE") if self.app.as_ref().is_some_and(|a| a.0 == m.src) => {
                return Ok(Some(Flow::Ended))
            }
            (NS_RECV, "RECEIVER_STATUS") => return self.receiver_status(link, &v["status"]),
            (NS_RECV, "LAUNCH_ERROR" | "INVALID_REQUEST") => {
                self.launching = None;
                let why = v["reason"].as_str().unwrap_or("launch failed").to_string();
                if let Some(p) = self.pending.take() {
                    let _ = p.reply.send(Err(why));
                }
            }
            (NS_MEDIA, "MEDIA_STATUS") => {
                self.media_status(&v);
                if self.media_id.is_some() && self.waiting.is_none() {
                    if let Some(v) = self.later.take() {
                        self.command(link, Cmd::Media(v))?;
                    }
                }
            }
            (NS_MEDIA, "LOAD_FAILED" | "LOAD_CANCELLED" | "INVALID_REQUEST" | "ERROR") => {
                let req = v["requestId"].as_u64();
                if self.waiting.as_ref().map(|w| w.0) == req {
                    if let Some((_, r, _)) = self.waiting.take() {
                        let _ = r.send(Err(format!("{kind} {}", v["detailedErrorCode"])));
                    }
                }
            }
            _ => {}
        }
        Ok(None)
    }

    fn serve(&mut self, link: &mut Link, rx: &Receiver<Cmd>) -> Flow {
        self.joined = false;
        let id = self.next();
        let hello = link
            .send(PLATFORM, NS_CONN, &json!({"type": "CONNECT"}))
            .and_then(|_| {
                link.send(
                    PLATFORM,
                    NS_RECV,
                    &json!({"type": "GET_STATUS", "requestId": id}),
                )
            });
        if let Err(e) = hello {
            return Flow::Lost(e);
        }
        self.set_conn("connected");
        let mut ping = Instant::now();
        self.poll_at = Instant::now() + POLL_EVERY;
        loop {
            loop {
                match rx.try_recv() {
                    Ok(Cmd::Close) | Err(TryRecvError::Disconnected) => return Flow::Close,
                    Ok(c) => {
                        if let Err(e) = self.command(link, c) {
                            return Flow::Lost(e);
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                }
            }
            self.expire();
            let mut beat = || -> Result<(), String> {
                if ping.elapsed() >= PING_EVERY {
                    ping = Instant::now();
                    link.send(PLATFORM, NS_BEAT, &json!({"type": "PING"}))?;
                }
                // odbiornik zgłasza stan tylko przy zmianach, pozycja dryfuje, a głośności nie ogłasza wcale
                if Instant::now() >= self.poll_at {
                    self.poll_at = Instant::now() + POLL_EVERY;
                    self.req += 1;
                    let id = self.req;
                    link.send(
                        PLATFORM,
                        NS_RECV,
                        &json!({"type": "GET_STATUS", "requestId": id}),
                    )?;
                    if let Some((tid, _)) = self
                        .app
                        .clone()
                        .filter(|_| self.joined && self.status.player == "PLAYING")
                    {
                        self.req += 1;
                        let id = self.req;
                        link.send(
                            &tid,
                            NS_MEDIA,
                            &json!({"type": "GET_STATUS", "requestId": id}),
                        )?;
                    }
                }
                Ok(())
            };
            if let Err(e) = beat() {
                return Flow::Lost(e);
            }
            if link.last_rx.elapsed() > DEAD_AFTER {
                return Flow::Lost("device stopped answering".into());
            }
            let msgs = match link.recv() {
                Ok(m) => m,
                Err(e) => return Flow::Lost(e),
            };
            for m in msgs {
                match self.handle(link, m) {
                    Ok(None) => {}
                    Ok(Some(flow)) => return flow,
                    Err(e) => return Flow::Lost(e),
                }
            }
        }
    }

    fn goodbye(&mut self, link: &mut Link) {
        if let Some((tid, sid)) = self.app.take() {
            let id = self.next();
            let _ = link.send(
                PLATFORM,
                NS_RECV,
                &json!({"type": "STOP", "sessionId": sid, "requestId": id}),
            );
            let _ = link.send(&tid, NS_CONN, &json!({"type": "CLOSE"}));
        }
        let _ = link.send(PLATFORM, NS_CONN, &json!({"type": "CLOSE"}));
        link.tls.conn.send_close_notify();
        let _ = link.tls.flush();
    }

    // przerwa przed ponownym połączeniem; zamknięcie działa od razu, a wczytanie poczeka na odbiornik
    fn idle(&mut self, rx: &Receiver<Cmd>, wait: Duration) -> bool {
        let end = Instant::now() + wait;
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(Cmd::Close) | Err(mpsc::RecvTimeoutError::Disconnected) => return false,
                Ok(Cmd::Load {
                    media,
                    start,
                    autoplay,
                    reply,
                }) => {
                    let p = Pending {
                        media,
                        start,
                        autoplay,
                        reply,
                    };
                    if let Some(old) = self.pending.replace(p) {
                        let _ = old.reply.send(Err("superseded".into()));
                    }
                }
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => break,
            }
        }
        true
    }
}

fn run(dev: Device, session: u64, rx: Receiver<Cmd>, emit: Emit) {
    let mut s = Session {
        emit,
        status: Status {
            session,
            conn: "connecting",
            device: dev.name.clone(),
            volume: 1.0,
            ..Status::default()
        },
        req: 0,
        app: None,
        joined: false,
        media_id: None,
        launching: None,
        pending: None,
        waiting: None,
        later: None,
        poll_at: Instant::now(),
    };
    s.emit();
    let mut fails = 0u32;
    let mut ever = false;
    loop {
        match Link::open(&dev.host, dev.port) {
            Ok(mut link) => {
                fails = 0;
                ever = true;
                match s.serve(&mut link, &rx) {
                    Flow::Close => {
                        s.goodbye(&mut link);
                        s.finish(None);
                        break;
                    }
                    Flow::Ended => {
                        s.finish(None);
                        break;
                    }
                    Flow::Lost(e) => {
                        crate::diag::warn(format!("[Zenith] cast link lost: {e}"));
                        // zapytanie wysłane przed zerwaniem nie dostanie już odpowiedzi
                        if let Some((_, r, _)) = s.waiting.take() {
                            let _ = r.send(Err("connection lost".into()));
                        }
                        s.set_conn("reconnecting");
                        // telewizor, który przyjmuje połączenie i od razu je zrywa, nie może kręcić pętlą bez przerwy
                        if !s.idle(&rx, Duration::from_secs(1)) {
                            s.finish(None);
                            break;
                        }
                    }
                }
            }
            Err(e) => {
                fails += 1;
                // pierwsze połączenie zawodzi od razu, żeby okno nie czekało minutę na wyłączony telewizor
                if fails > 5 || !ever {
                    s.finish(Some(e));
                    break;
                }
                s.set_conn("reconnecting");
                if !s.idle(&rx, Duration::from_secs(1 << fails.min(4))) {
                    s.finish(None);
                    break;
                }
            }
        }
    }
}

static CURRENT: AtomicU64 = AtomicU64::new(0);
static SESSION: Mutex<Option<Sender<Cmd>>> = Mutex::new(None);
// DLNA i AirPlay dostają AAC, bo Opus w WebM gra tylko Chromecast
static AAC: AtomicBool = AtomicBool::new(false);

static HOST: Mutex<String> = Mutex::new(String::new());

pub fn connect(dev: Device, emit: Emit) -> u64 {
    HOST.lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone_from(&dev.host);
    let session = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
    // googlevideo wiąże link z adresem pytającego, a telewizor wychodzi do sieci przez wspólne IPv4
    crate::player::PREFER_V4.store(true, Ordering::SeqCst);
    AAC.store(
        matches!(dev.kind.as_str(), "dlna" | "airplay"),
        Ordering::SeqCst,
    );
    let (tx, rx) = mpsc::channel();
    if let Some(old) = SESSION
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .replace(tx)
    {
        let _ = old.send(Cmd::Close);
    }
    let _ = std::thread::Builder::new()
        .name("cast".into())
        .spawn(move || {
            match dev.kind.as_str() {
                "dlna" => renderer::run(dev, session, rx, emit, renderer::dlna::open),
                "airplay" => renderer::run(dev, session, rx, emit, renderer::airplay::open),
                "fcast" => renderer::run(dev, session, rx, emit, renderer::fcast::open),
                _ => run(dev, session, rx, emit),
            }
            if CURRENT.load(Ordering::SeqCst) == session {
                crate::player::PREFER_V4.store(false, Ordering::SeqCst);
                renderer::share::close();
            }
        });
    session
}

pub fn send(cmd: Cmd) -> Result<(), String> {
    SESSION
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .ok_or("not casting")?
        .send(cmd)
        .map_err(|_| "not casting".to_string())
}

// ostatni stan bieżącej sesji z chwilą odebrania; bez okna steruje nim silnik
static LAST: Mutex<Option<(std::time::Instant, Status)>> = Mutex::new(None);

fn remember(s: &Status) {
    let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
    *g = (s.conn != "closed").then(|| (std::time::Instant::now(), s.clone()));
}

/// Stan telewizora z pozycją liczoną od ostatniego zgłoszenia; None, gdy nic nie castujemy.
pub fn live() -> Option<Status> {
    let g = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let (at, s) = g.as_ref()?;
    let mut s = s.clone();
    if s.player == "PLAYING" {
        s.time += at.elapsed().as_secs_f64();
    }
    if s.duration > 0.0 {
        s.time = s.time.min(s.duration);
    }
    Some(s)
}

/// Utwór z kolejki silnika na telewizor, tą samą drogą co z okna.
pub async fn load_track_at(t: &Value, start: f64, autoplay: bool) -> Result<Status, String> {
    let text = |k: &str| t[k].as_str().unwrap_or("").to_string();
    let cover = t["coverLarge"]
        .as_str()
        .or(t["cover"].as_str())
        .map(str::to_string);
    let album = t["album"].as_str().map(str::to_string);
    cast_load(
        text("id"),
        text("title"),
        text("artist"),
        album,
        cover,
        start,
        autoplay,
    )
    .await
}

pub fn disconnect() {
    if let Some(tx) = SESSION.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = tx.send(Cmd::Close);
    }
}

/// Odbiorniki ogłaszające usługę przez mDNS; `name` daje id i nazwę albo None, gdy urządzenie się nie nadaje.
pub(crate) fn browse(
    service: &str,
    wait: Duration,
    name: impl Fn(&mdns_sd::ResolvedService) -> Option<(String, String)>,
) -> Vec<Device> {
    let Ok(daemon) = mdns_sd::ServiceDaemon::new() else {
        return Vec::new();
    };
    let mut out: Vec<Device> = Vec::new();
    if let Ok(rx) = daemon.browse(service) {
        let end = Instant::now() + wait;
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(mdns_sd::ServiceEvent::ServiceResolved(s)) => {
                    let ip = s
                        .get_addresses_v4()
                        .into_iter()
                        .find(|ip| crate::renderer::device_ip(*ip));
                    let Some((ip, (id, name))) = ip.zip(name(&s)) else {
                        continue;
                    };
                    if out.iter().all(|d| d.id != id) {
                        out.push(Device {
                            id,
                            name,
                            host: ip.to_string(),
                            port: s.get_port(),
                            kind: String::new(),
                            path: String::new(),
                        });
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }
    let _ = daemon.shutdown();
    out
}

pub fn discover(wait: Duration) -> Vec<Device> {
    let found = browse("_googlecast._tcp.local.", wait, |s| {
        let id = s.get_property_val_str("id").unwrap_or(&s.fullname);
        let name = s
            .get_property_val_str("fn")
            .or_else(|| s.fullname.split('.').next())
            .unwrap_or("Chromecast");
        Some((id.to_string(), name.to_string()))
    });
    let kind = |d: Device| Device {
        kind: "chromecast".into(),
        ..d
    };
    found.into_iter().map(kind).collect()
}

fn bound_to_v6(url: &str) -> bool {
    query_param(url, "ip").is_some_and(|ip| ip.contains(':'))
}

fn query_param(url: &str, key: &str) -> Option<String> {
    url::Url::parse(url)
        .ok()?
        .query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}

async fn direct_url(id: &str) -> Result<String, String> {
    crate::stream::get_stream_url(id.to_string(), None).await?;
    // kawałki HLS i SABR skleja dopiero nasze proxy, a telewizor go nie widzi
    let ours = |u: &str| crate::hls::is(u) || crate::sabr::is(u);
    let up = crate::stream_proxy::current_upstream(id).filter(|u| !ours(&u.url));
    if let Some(up) = up.filter(|u| !bound_to_v6(&u.url)) {
        return Ok(up.url);
    }
    // pobrany plik nie ma linku, a link przez IPv6 komputera telewizor dostałby z błędem 403
    crate::stream::evict_cached_url(id);
    castable_url(String::new(), |n, failed| async move {
        crate::stream::recover_upstream(id, n, &failed).await
    })
    .await
    .ok_or_else(|| "no stream".to_string())
}

// pierwszy zestaw klientów bywa zablokowany, a kolejne dają link; ten przez IPv6 telewizor dostałby z 403
async fn castable_url<F, Fut>(mut failed: String, recover: F) -> Option<String>
where
    F: Fn(usize, String) -> Fut,
    Fut: std::future::Future<Output = Option<crate::stream_proxy::Upstream>>,
{
    for n in 0..crate::stream::RECOVERY_ATTEMPTS {
        let Some(u) = recover(n, failed.clone()).await else {
            continue;
        };
        if !bound_to_v6(&u.url) {
            return Some(u.url);
        }
        failed = u.url;
    }
    None
}

async fn share(id: &str) -> Result<String, String> {
    let host = HOST.lock().unwrap_or_else(|e| e.into_inner()).clone();
    renderer::share::url(id, &host).await
}

async fn aac_url(id: &str) -> Result<String, String> {
    match crate::player::fetch_aac(id).await {
        Some(d) => Ok(d.url),
        // odbiornik, który zna Opus (np. Kodi), zagra wtedy zwykły strumień
        None => direct_url(id).await,
    }
}

fn media(url: &str, title: &str, artist: &str, album: &str, cover: &str) -> Value {
    let mime = query_param(url, "mime").unwrap_or_else(|| "audio/mp4".into());
    let images: Vec<Value> = [cover]
        .iter()
        .filter(|c| c.starts_with("https://"))
        .map(|c| json!({ "url": c }))
        .collect();
    json!({
        "contentId": url,
        "contentUrl": url,
        "streamType": "BUFFERED",
        "contentType": mime,
        "metadata": {
            "metadataType": 3,
            "title": title,
            "artist": artist,
            "albumName": album,
            "images": images
        }
    })
}

static DEVICES: Mutex<Vec<Device>> = Mutex::new(Vec::new());

pub async fn cast_discover() -> Vec<Device> {
    let wait = Duration::from_millis(2500);
    let found = crate::rt::spawn_blocking(move || {
        std::thread::scope(|s| {
            let dlna = s.spawn(|| renderer::dlna::discover(wait));
            let airplay = s.spawn(|| renderer::airplay::discover(wait));
            let fcast = s.spawn(|| renderer::fcast::discover(wait));
            let mut all = discover(wait);
            all.extend(dlna.join().unwrap_or_default());
            all.extend(airplay.join().unwrap_or_default());
            all.extend(fcast.join().unwrap_or_default());
            all.sort_by_key(|a| (a.name.to_lowercase(), a.kind.clone()));
            all
        })
    })
    .await
    .unwrap_or_default();
    let mut known = DEVICES.lock().unwrap_or_else(|e| e.into_inner());
    for d in &found {
        known.retain(|k| k.id != d.id);
        known.push(d.clone());
    }
    found
}

/// Okno: urządzenie z ostatniego wykrywania; `on_status` dostaje stan tylko bieżącej sesji.
pub fn connect_native(
    id: &str,
    on_status: impl Fn(&Status) + Send + Sync + 'static,
) -> Result<u64, String> {
    let dev = seen(id).ok_or("unknown device")?;
    Ok(connect(
        dev,
        Arc::new(move |s: &Status| {
            if s.session == CURRENT.load(Ordering::SeqCst) {
                remember(s);
                crate::native_audio::headless::on_cast(s);
                on_status(s);
            }
        }),
    ))
}

fn seen(id: &str) -> Option<Device> {
    let all = DEVICES.lock().unwrap_or_else(|e| e.into_inner());
    all.iter().find(|d| d.id == id).cloned()
}

/// Prosi telewizor z AirPlay 2 o pokazanie kodu.
pub async fn pair_start(id: String) -> Result<(), String> {
    let dev = seen(&id).ok_or("unknown device")?;
    let task = crate::rt::spawn_blocking(move || renderer::airplay::pair_start(&dev));
    task.await.map_err(|e| e.to_string())?
}

pub async fn pair_finish(pin: String) -> Result<(), String> {
    let task = crate::rt::spawn_blocking(move || renderer::airplay::pair_finish(&pin));
    task.await.map_err(|e| e.to_string())?
}

#[allow(clippy::too_many_arguments)]
pub async fn cast_load(
    id: String,
    title: String,
    artist: String,
    album: Option<String>,
    cover: Option<String>,
    start: f64,
    autoplay: bool,
) -> Result<Status, String> {
    crate::stream::validate_video_id(&id).map_err(|_| "not castable".to_string())?;
    let aac = AAC.load(Ordering::SeqCst);
    // bez internetu telewizor nie sięgnie do YouTube, ale pobrany plik poda mu ten komputer
    let ours = crate::local_files::is_local_id(&id) || crate::downloads::only_saved();
    let live = crate::live::is_id(&id);
    let station = crate::live::address(&id).filter(|_| live);
    let mut url = if live {
        station.clone().ok_or("no stream")?.0
    } else if ours {
        share(&id).await?
    } else {
        let found = match aac {
            true => aac_url(&id).await,
            false => direct_url(&id).await,
        };
        match found {
            Ok(u) => u,
            Err(e) => share(&id).await.map_err(|_| e)?,
        }
    };
    let (album, cover) = (album.unwrap_or_default(), cover.unwrap_or_default());
    for retry in [false, true] {
        let (reply, rx) = tokio::sync::oneshot::channel();
        let mut media = media(&url, &title, &artist, &album, &cover);
        if let Some((_, mime)) = &station {
            media["streamType"] = "LIVE".into();
            media["contentType"] = (*mime).into();
        }
        send(Cmd::Load {
            media,
            start: start.max(0.0),
            autoplay,
            reply,
        })?;
        match rx.await.map_err(|_| "cast closed".to_string())? {
            // link z pamięci mógł wygasnąć albo telewizor dostał 403; jedna próba ze świeżym
            Err(e) if !retry && e.starts_with("LOAD_FAILED") => {
                url = if ours || live {
                    return Err(e);
                } else if aac {
                    aac_url(&id).await?
                } else {
                    castable_url(url.clone(), |n, failed| {
                        let id = id.clone();
                        async move { crate::stream::recover_upstream(&id, n, &failed).await }
                    })
                    .await
                    .ok_or(e)?
                };
            }
            r => return r,
        }
    }
    Err("load failed".into())
}

pub fn cast_cmd(op: String, value: Option<f64>) -> Result<(), String> {
    let v = value.unwrap_or(0.0);
    send(match op.as_str() {
        "play" => Cmd::Media(json!({"type": "PLAY"})),
        "pause" => Cmd::Media(json!({"type": "PAUSE"})),
        "seek" => Cmd::Media(json!({"type": "SEEK", "currentTime": v.max(0.0)})),
        "volume" => Cmd::Volume(json!({"level": v.clamp(0.0, 1.0)})),
        "mute" => Cmd::Volume(json!({"muted": v > 0.0})),
        _ => return Err("unknown cast op".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_state_runs_the_clock_only_while_playing_and_ends_with_the_session() {
        let mut s = Status {
            conn: "connected",
            player: "PLAYING".into(),
            time: 10.0,
            duration: 10.5,
            ..Default::default()
        };
        remember(&s);
        std::thread::sleep(std::time::Duration::from_millis(30));
        let t = live().unwrap().time;
        assert!(t > 10.0 && t <= 10.5, "{t}");
        s.player = "PAUSED".into();
        remember(&s);
        assert_eq!(live().unwrap().time, 10.0);
        s.conn = "closed";
        remember(&s);
        assert!(live().is_none());
    }

    #[test]
    fn a_launch_the_receiver_ignores_ends_the_load_instead_of_hanging() {
        let session = |launching| {
            let (reply, rx) = tokio::sync::oneshot::channel();
            let s = Session {
                emit: Arc::new(|_: &Status| {}),
                status: Status::default(),
                req: 0,
                app: None,
                joined: false,
                media_id: None,
                launching,
                pending: Some(Pending {
                    media: Value::Null,
                    start: 0.0,
                    autoplay: true,
                    reply,
                }),
                waiting: None,
                later: None,
                poll_at: Instant::now(),
            };
            (s, rx)
        };
        let (mut fresh, mut rx) = session(Some(Instant::now()));
        fresh.expire();
        assert!(rx.try_recv().is_err() && fresh.launching.is_some());
        let (mut old, mut rx) =
            session(Instant::now().checked_sub(LOAD_TIMEOUT + Duration::from_secs(1)));
        old.expire();
        assert!(matches!(rx.try_recv(), Ok(Err(e)) if e == "launch timed out"));
        assert!(
            old.launching.is_none(),
            "kolejne ładowanie musi znów wysłać LAUNCH"
        );
    }

    #[test]
    fn a_fresh_cast_link_comes_from_any_client_set_and_never_through_ipv6() {
        let up = |url: &str| crate::stream_proxy::Upstream {
            url: url.into(),
            user_agent: String::new(),
        };
        let v6 = "https://rr.googlevideo.com/videoplayback?ip=2a01%3A1%3A%3A1&mime=audio%2Fwebm";
        let v4 = "https://rr.googlevideo.com/videoplayback?ip=1.2.3.4&mime=audio%2Fmp4";
        let tried = Mutex::new(Vec::new());
        let got = crate::rt::block_on(castable_url("old".into(), |n, failed| {
            tried.lock().unwrap().push((n, failed));
            let r = match n {
                0 => None,
                1 => Some(up(v6)),
                _ => Some(up(v4)),
            };
            async move { r }
        }));
        assert_eq!(got.as_deref(), Some(v4));
        let tried = tried.into_inner().unwrap();
        assert_eq!(tried.len(), crate::stream::RECOVERY_ATTEMPTS);
        assert_eq!(tried[2].1, v6, "link przez IPv6 liczy się jako nieudany");
    }

    #[test]
    fn cast_message_round_trip() {
        let long = "x".repeat(300);
        let frame = encode("sender-0", "receiver-0", NS_MEDIA, &long);
        let len = u32::from_be_bytes([frame[0], frame[1], frame[2], frame[3]]) as usize;
        assert_eq!(len, frame.len() - 4);
        let mut buf = frame[..10].to_vec();
        assert!(take_frames(&mut buf).unwrap().is_empty());
        buf.extend_from_slice(&frame[10..]);
        buf.extend_from_slice(&frame);
        let frames = take_frames(&mut buf).unwrap();
        assert_eq!(frames.len(), 2);
        assert!(buf.is_empty());
        let m = decode(&frames[0]).unwrap();
        assert_eq!(
            m,
            Msg {
                src: "sender-0".into(),
                ns: NS_MEDIA.into(),
                payload: long
            }
        );
        assert!(take_frames(&mut vec![0xff, 0xff, 0xff, 0xff]).is_err());
        assert!(decode(&[0x12, 0x05, b'a']).is_none());
    }

    #[test]
    fn stream_urls_for_the_tv() {
        assert!(bound_to_v6(
            "https://r1.googlevideo.com/videoplayback?ip=2a02%3A1%3A%3A5&mime=audio%2Fwebm"
        ));
        let m = media(
            "https://r1.googlevideo.com/videoplayback?ip=1.2.3.4&mime=audio%2Fwebm",
            "T",
            "A",
            "",
            "",
        );
        assert_eq!(m["contentType"], "audio/webm");
        assert_eq!(m["metadata"]["images"], json!([]));
        assert!(!bound_to_v6(
            "https://r1.googlevideo.com/videoplayback?ip=1.2.3.4"
        ));
    }
}

// cargo test -q --lib -- --ignored cast_live --nocapture; ZENITH_CAST_HOST wybiera urządzenie, ZENITH_CAST_ID utwór
#[cfg(test)]
mod live {
    use super::*;

    fn wait_for(
        rx: &Receiver<Status>,
        what: &str,
        secs: u64,
        ok: impl Fn(&Status) -> bool,
    ) -> Status {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            let left = end
                .checked_duration_since(Instant::now())
                .unwrap_or_else(|| panic!("timed out waiting for {what}"));
            let s = rx
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
            println!(
                "  [{what}] conn={} player={} idle={} t={:.1}/{:.1} vol={:.2} muted={} err={}",
                s.conn, s.player, s.idle, s.time, s.duration, s.volume, s.muted, s.error
            );
            assert_ne!(s.conn, "closed", "session closed while waiting for {what}");
            if ok(&s) {
                return s;
            }
        }
    }

    fn pause_for(rx: &Receiver<Status>, secs: u64) {
        let end = Instant::now() + Duration::from_secs(secs);
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            if let Ok(s) = rx.recv_timeout(left) {
                println!("  [watch] player={} t={:.1}", s.player, s.time);
            }
        }
    }

    // po panice wątek sesji musi jeszcze zdążyć wysłać STOP, inaczej telewizor gra dalej
    struct StopOnDrop(Option<(f64, bool)>);

    impl Drop for StopOnDrop {
        fn drop(&mut self) {
            if let Some((level, muted)) = self.0 {
                let _ = send(Cmd::Volume(json!({ "level": level })));
                let _ = send(Cmd::Volume(json!({ "muted": muted })));
            }
            disconnect();
            std::thread::sleep(Duration::from_millis(1500));
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "casts to a real device on the LAN"]
    async fn cast_live() {
        let want = std::env::var("ZENITH_CAST_HOST").ok();
        let found = tokio::task::spawn_blocking(|| discover(Duration::from_secs(4)))
            .await
            .unwrap();
        println!("discovered: {found:?}");
        let dev = found
            .into_iter()
            .find(|d| want.as_deref().is_none_or(|h| d.host == h))
            .expect("no cast device on the LAN");
        let (tx, rx) = mpsc::channel();
        connect(
            dev,
            Arc::new(move |s: &Status| {
                let _ = tx.send(s.clone());
            }),
        );
        let mut guard = StopOnDrop(None);
        wait_for(&rx, "connected", 10, |s| s.conn == "connected");
        let st0 = wait_for(&rx, "receiver status", 10, |_| true);
        let (vol0, muted0) = (st0.volume, st0.muted);
        guard.0 = Some((vol0, muted0));

        crate::player_js::init(std::env::temp_dir().join("zenith-live-player"));
        let id = std::env::var("ZENITH_CAST_ID").unwrap_or_else(|_| "dQw4w9WgXcQ".into());
        // ZENITH_CAST_JS sprawdza zapasowych klientów z JS, którzy zwykle dają WebM z Opusem
        let direct = match std::env::var("ZENITH_CAST_JS") {
            Ok(_) => None,
            Err(_) => crate::player::fetch_direct_audio(&id).await,
        };
        let got = match direct {
            Some(g) => g,
            None => {
                crate::player::resolve_with(&id, crate::resolve_plan::GUEST_JS, None)
                    .await
                    .expect("no stream for the test track")
                    .0
            }
        };
        println!(
            "stream ip={:?} mime={:?} itag={:?}",
            query_param(&got.url, "ip"),
            query_param(&got.url, "mime"),
            query_param(&got.url, "itag")
        );
        let cover = format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg");
        let (reply, loaded) = tokio::sync::oneshot::channel();
        send(Cmd::Load {
            media: media(&got.url, "Zenith cast test", "Zenith", "Live test", &cover),
            start: 0.0,
            autoplay: true,
            reply,
        })
        .unwrap();
        let st = loaded.await.unwrap();
        println!("LOAD answered: {st:?}");
        let st = st.expect("device refused the stream");
        if st.player != "PLAYING" {
            wait_for(&rx, "playing", 30, |s| s.player == "PLAYING");
        }
        pause_for(&rx, 10);

        send(Cmd::Media(json!({"type": "PAUSE"}))).unwrap();
        wait_for(&rx, "paused", 10, |s| s.player == "PAUSED");
        send(Cmd::Media(json!({"type": "SEEK", "currentTime": 60.0}))).unwrap();
        wait_for(&rx, "seeked", 10, |s| (s.time - 60.0).abs() < 2.0);
        send(Cmd::Media(json!({"type": "PLAY"}))).unwrap();
        wait_for(&rx, "resumed", 10, |s| s.player == "PLAYING");
        pause_for(&rx, 4);

        let probe = if vol0 > 0.1 { vol0 - 0.05 } else { vol0 + 0.05 };
        send(Cmd::Volume(json!({ "level": probe }))).unwrap();
        wait_for(&rx, "volume probe", 10, |s| (s.volume - probe).abs() < 0.02);
        send(Cmd::Volume(json!({ "level": vol0 }))).unwrap();
        wait_for(&rx, "volume restored", 10, |s| {
            (s.volume - vol0).abs() < 0.02
        });
        // zmiana poziomu wyłącza wyciszenie telewizora, więc przywracamy je osobno
        send(Cmd::Volume(json!({ "muted": muted0 }))).unwrap();
        wait_for(&rx, "mute restored", 10, |s| s.muted == muted0);

        send(Cmd::Media(json!({"type": "STOP"}))).unwrap();
        wait_for(&rx, "stopped", 10, |s| s.player == "IDLE");
        disconnect();
        let end = Instant::now() + Duration::from_secs(10);
        while let Ok(s) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            println!("  [disconnect] conn={}", s.conn);
            if s.conn == "closed" {
                assert!(s.error.is_empty(), "{}", s.error);
                return;
            }
        }
        panic!("session did not close");
    }
}
