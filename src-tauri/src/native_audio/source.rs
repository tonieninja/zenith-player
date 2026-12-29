use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

static SPOOL_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn set_spool_dir(dir: PathBuf) {
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("zaudio-") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let _ = SPOOL_DIR.set(dir);
}

fn spool_file() -> Option<std::fs::File> {
    use std::sync::atomic::AtomicU64;
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = SPOOL_DIR.get()?;
    let path = dir.join(format!(
        "zaudio-{}-{}.part",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let mut o = std::fs::OpenOptions::new();
    o.read(true).write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.custom_flags(0x0400_0000);
    }
    let f = o.open(&path).ok()?;
    #[cfg(unix)]
    let _ = std::fs::remove_file(&path);
    Some(f)
}

const MEM_MAX: usize = 256 * 1024 * 1024;

enum Store {
    Mem(Vec<u8>),
    Disk(std::fs::File, u64),
}

impl Default for Store {
    fn default() -> Self {
        Store::Mem(Vec::new())
    }
}

#[cfg(unix)]
fn pread(f: &std::fs::File, out: &mut [u8], at: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(f, out, at)
}
#[cfg(windows)]
fn pread(f: &std::fs::File, out: &mut [u8], at: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(f, out, at)
}
#[cfg(unix)]
fn pwrite(f: &std::fs::File, data: &[u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(f, data, at)
}
#[cfg(windows)]
fn pwrite(f: &std::fs::File, data: &[u8], at: u64) -> io::Result<()> {
    let mut done = 0;
    while done < data.len() {
        let n = std::os::windows::fs::FileExt::seek_write(f, &data[done..], at + done as u64)?;
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        done += n;
    }
    Ok(())
}

impl Store {
    // bez pliku tymczasowego bufor idzie do RAM; 9 h nagranie to setki MB, a nieudana alokacja zabija proces
    fn sized(total: u64) -> Option<Store> {
        if let Some(f) = spool_file() {
            if f.set_len(total).is_ok() {
                return Some(Store::Disk(f, total));
            }
        }
        (total <= MEM_MAX as u64).then(|| Store::Mem(vec![0u8; total as usize]))
    }

    fn len(&self) -> u64 {
        match self {
            Store::Mem(v) => v.len() as u64,
            Store::Disk(_, n) => *n,
        }
    }

    fn put(&mut self, at: u64, data: &[u8]) -> io::Result<()> {
        // odpowiedź bez długości (chunked, na żywo) też idzie do pliku, a w RAM ma ten sam sufit co sized
        if matches!(self, Store::Mem(v) if v.is_empty()) {
            if let Some(f) = spool_file() {
                *self = Store::Disk(f, 0);
            }
        }
        match self {
            Store::Mem(v) => {
                let end = at as usize + data.len();
                if end > MEM_MAX {
                    return Err(io::Error::other("audio buffer over 256 MB"));
                }
                if v.len() < end {
                    v.resize(end, 0);
                }
                v[at as usize..end].copy_from_slice(data);
                Ok(())
            }
            Store::Disk(f, n) => {
                pwrite(f, data, at)?;
                *n = (*n).max(at + data.len() as u64);
                Ok(())
            }
        }
    }

    fn get(&self, at: u64, out: &mut [u8]) -> io::Result<usize> {
        match self {
            Store::Mem(v) => {
                let a = (at as usize).min(v.len());
                let n = out.len().min(v.len() - a);
                out[..n].copy_from_slice(&v[a..a + n]);
                Ok(n)
            }
            Store::Disk(f, _) => {
                let mut got = 0;
                while got < out.len() {
                    let n = pread(f, &mut out[got..], at + got as u64)?;
                    if n == 0 {
                        break;
                    }
                    got += n;
                }
                Ok(got)
            }
        }
    }
}

#[derive(Default)]
struct Data {
    bytes: Store,
    total: Option<u64>,
    filled: Vec<(u64, u64)>,
    done: bool,
    err: Option<String>,
    mime: String,
    want: Option<u64>,
    cursor: u64,
    // utwór ze Spotify leży tu tak, jak przyszedł, i rozszyfrowuje się dopiero przy czytaniu
    key: Option<[u8; 16]>,
}

impl Data {
    fn has(&self, pos: u64) -> Option<u64> {
        self.filled
            .iter()
            .find(|(a, b)| *a <= pos && pos < *b)
            .map(|(_, b)| *b)
    }

    fn mark(&mut self, a: u64, b: u64) {
        self.filled.push((a, b));
        self.filled.sort_unstable();
        let mut out: Vec<(u64, u64)> = Vec::with_capacity(self.filled.len());
        for (s, e) in self.filled.drain(..) {
            match out.last_mut() {
                Some(l) if s <= l.1 => l.1 = l.1.max(e),
                _ => out.push((s, e)),
            }
        }
        self.filled = out;
        if let Some(t) = self.total {
            if self.filled.first() == Some(&(0, t)) {
                self.done = true;
            }
        }
    }

    fn next_gap(&self, from: u64) -> Option<u64> {
        let total = self.total?;
        let gap_at = |p: u64| -> Option<u64> {
            let mut p = p;
            for (a, b) in &self.filled {
                if p < *a {
                    return Some(p);
                }
                if p < *b {
                    p = *b;
                }
            }
            (p < total).then_some(p)
        };
        gap_at(from).or_else(|| gap_at(0))
    }
}

#[derive(Default)]
pub struct Buf {
    d: Mutex<Data>,
    cv: Condvar,
    cancel: AtomicBool,
    preempt: AtomicU64,
}

const JUMP: u64 = 384 * 1024;
const PREEMPTED: &str = "preempted";

pub fn preempted(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::Other && e.to_string() == PREEMPTED
}

impl Buf {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.cv.notify_all();
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn healthy(&self) -> bool {
        !self.cancelled() && self.lock().err.is_none()
    }

    // niezależna kopia pobranego pliku: anulowanie jednego decku nie zrywa odczytu drugiemu
    pub fn fork(&self) -> Option<Arc<Buf>> {
        let d = self.lock();
        if !d.done || d.err.is_some() || self.cancelled() {
            return None;
        }
        let bytes = match &d.bytes {
            Store::Mem(v) => Store::Mem(v.clone()),
            Store::Disk(f, n) => Store::Disk(f.try_clone().ok()?, *n),
        };
        let b = Buf::default();
        {
            let mut n = b.lock();
            n.bytes = bytes;
            n.total = d.total;
            n.filled = d.filled.clone();
            n.done = true;
            n.mime = d.mime.clone();
            n.key = d.key;
        }
        Some(Arc::new(b))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Data> {
        self.d.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn mime(&self) -> String {
        self.lock().mime.clone()
    }

    // (pobrane bajty, rozmiar pliku); po skoku w przód pobrane bywają dwa rozłączne zakresy
    pub fn progress(&self) -> (u64, Option<u64>) {
        let d = self.lock();
        (d.filled.iter().map(|(a, b)| b - a).sum(), d.total)
    }

    pub fn from_bytes(bytes: Vec<u8>, mime: &str) -> Arc<Buf> {
        let b = Buf::default();
        {
            let mut d = b.lock();
            let n = bytes.len() as u64;
            d.total = Some(n);
            d.bytes = Store::Mem(bytes);
            d.mark(0, n);
            d.done = true;
            d.mime = mime.into();
        }
        Arc::new(b)
    }

    pub fn wait_header(&self) -> Result<(), String> {
        let mut d = self.lock();
        loop {
            if self.cancelled() {
                return Err("cancelled".into());
            }
            if let Some(e) = &d.err {
                return Err(e.clone());
            }
            // strumień bez długości to radio na żywo: 64 kB przy 48 kb/s przychodziłoby 10 s
            // serwer wysyła na raz ok. 50 kB, a dalsze czekają na potwierdzenie, czyli jeszcze jedną podróż do niego
            let enough = if d.total.is_none() { 16 } else { 32 } * 1024;
            if d.done || d.has(0).is_some_and(|e| e >= enough) {
                return Ok(());
            }
            d = self.cv.wait(d).unwrap_or_else(|p| p.into_inner());
        }
    }

    // seek nie czeka na bajty z sieci, których po nim i tak nikt nie przeczyta (zawieszone łącze: do 120 s)
    pub fn interrupt(&self) {
        self.preempt.fetch_add(1, Ordering::SeqCst);
        // przejście przez blokadę: czytelnik między sprawdzeniem licznika a wait nie zgubi pobudki
        drop(self.lock());
        self.cv.notify_all();
    }

    fn read_at(&self, pos: u64, out: &mut [u8]) -> io::Result<usize> {
        let gen = self.preempt.load(Ordering::SeqCst);
        let mut d = self.lock();
        loop {
            if self.cancelled() {
                // Interrupted symphonia ponawia w nieskończoność, a wątek dekodera kręciłby rdzeń na 100%
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "cancelled",
                ));
            }
            if let Some(end) = d.has(pos) {
                let n = ((end - pos) as usize).min(out.len());
                let n = d.bytes.get(pos, &mut out[..n])?;
                if let Some(key) = &d.key {
                    crate::spotify_source::decrypt(key, pos, &mut out[..n]);
                }
                return Ok(n);
            }
            if let Some(e) = &d.err {
                return Err(io::Error::other(e.clone()));
            }
            if d.total.is_some_and(|t| pos >= t) || (d.done && d.total.is_none()) {
                return Ok(0);
            }
            if self.preempt.load(Ordering::SeqCst) != gen {
                return Err(io::Error::other(PREEMPTED));
            }
            if d.total.is_some() && (pos < d.cursor || pos > d.cursor + JUMP) && d.want != Some(pos)
            {
                d.want = Some(pos);
                self.cv.notify_all();
            }
            d = self.cv.wait(d).unwrap_or_else(|p| p.into_inner());
        }
    }

    fn len(&self) -> Option<u64> {
        let d = self.lock();
        d.total.or(d.done.then_some(d.bytes.len()))
    }
}

fn client(local: bool) -> &'static reqwest::blocking::Client {
    static LOCAL: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    static NET: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    let cell = if local { &LOCAL } else { &NET };
    cell.get_or_init(|| {
        crate::win_proxy::wait();
        let b = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            // w blocking to limit na każdy odczyt, nie na całość; zawieszone połączenie wznawiamy od bieżącego bajtu
            .timeout(Duration::from_secs(120))
            // audio przychodzi skompresowane; dekompresja zgubiłaby Content-Length, z którego liczymy rozmiar pliku
            .no_gzip()
            .no_brotli()
            .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36");
        // bezczynne połączenie trzyma bufor odczytu, który przy pobieraniu urósł do 408 KB
        // certyfikaty Windows wczytują się 5 ms, a pierwszy utwór czeka na tego klienta; po http nie są potrzebne
        let b = if local {
            b.no_proxy().pool_max_idle_per_host(0).tls_built_in_root_certs(false)
        } else {
            b.pool_idle_timeout(Duration::from_secs(15))
        };
        b.build().unwrap_or_else(|_| reqwest::blocking::Client::new())
    })
}

fn is_local(url: &str) -> bool {
    url.starts_with("http://127.0.0.1") || url.starts_with("http://localhost")
}

pub fn open(url: &str) -> Arc<Buf> {
    let buf = Arc::new(Buf::default());
    let b = buf.clone();
    let url = url.to_string();
    std::thread::Builder::new()
        .name("zaudio-net".into())
        .spawn(move || download(&b, &url))
        .ok();
    buf
}

/// Czy YouTube odpowiada tą samą drogą i przez to samo proxy, którą idzie pobieranie audio.
pub(super) fn youtube_reachable() -> bool {
    client(false)
        .get("https://www.youtube.com/generate_204")
        .timeout(Duration::from_secs(5))
        .send()
        .is_ok_and(|r| r.status().is_success())
}

/// Cały plik jest już na dysku, więc wolno go przejrzeć do końca.
pub(super) fn on_disk(b: &Buf) -> bool {
    let d = b.lock();
    d.done && matches!(d.bytes, Store::Disk(..))
}

fn fail(b: &Buf, e: String) {
    b.lock().err = Some(e);
    b.cv.notify_all();
}

fn total_from(resp: &reqwest::blocking::Response) -> Option<u64> {
    if resp.status().as_u16() == 206 {
        return resp
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit('/').next())
            .and_then(|v| v.trim().parse().ok());
    }
    resp.content_length()
}

fn download(b: &Buf, url: &str) {
    if let Some(path) = url.strip_prefix("file://") {
        match std::fs::File::open(path).and_then(|f| f.metadata().map(|m| (f, m.len()))) {
            Ok((f, n)) => {
                let mut d = b.lock();
                d.total = Some(n);
                d.bytes = Store::Disk(f, n);
                d.mark(0, n);
                d.done = true;
            }
            Err(e) => fail(b, e.to_string()),
        }
        b.cv.notify_all();
        return;
    }
    let spotify = crate::spotify_source::opened(url);
    let (skip, urls) = match &spotify {
        Some(t) => (
            crate::spotify_source::HEAD,
            t.urls.iter().map(|u| &**u).collect(),
        ),
        None => (0, vec![url]),
    };
    if let Some(t) = &spotify {
        let mut d = b.lock();
        (d.key, d.mime) = (Some(t.key), "audio/ogg".into());
    }
    // stacja nie ma końca, więc zamknięte połączenie to zerwanie, a nie ostatni bajt
    let live = crate::live::is_id(url.rsplit('/').next().unwrap_or(""));
    let mut tries = 0u64;
    let mut from = 0u64;
    loop {
        if b.cancelled() {
            return;
        }
        {
            let mut d = b.lock();
            if d.err.is_some() {
                return;
            }
            if d.done {
                drop(d);
                crate::diag::debug("[zaudio] download complete".into());
                b.cv.notify_all();
                if let Some(whole) = b.fork() {
                    crate::heard::keep(url, whole.len().unwrap_or(0), Reader::new(whole));
                }
                return;
            }
            if let Some(w) = d.want.take() {
                from = w;
            } else if d.total.is_some() {
                match d.next_gap(from) {
                    Some(g) => from = g,
                    None => {
                        d.done = true;
                        continue;
                    }
                }
            }
            d.cursor = from;
        }
        let url = urls[tries as usize % urls.len()];
        let resp = match client(is_local(url))
            .get(url)
            .header(reqwest::header::RANGE, format!("bytes={}-", from + skip))
            .send()
        {
            // bez zakresu przyszłyby też bajty sprzed `skip`
            Ok(r) if r.status().is_success() && (skip == 0 || r.status().as_u16() == 206) => r,
            other => {
                tries += 1;
                let msg = match &other {
                    Ok(r) => format!("http {}", r.status()),
                    Err(e) => e.to_string(),
                };
                let fatal = match &other {
                    Ok(r) => {
                        let code = r.status().as_u16();
                        r.status().is_client_error() && code != 408 && code != 429
                    }
                    // adres źródła Spotify, które właśnie wyłączono
                    Err(e) => e.is_builder(),
                };
                // utwór ze Spotify, który nie ruszył, zagra z YouTube, więc nie ma na co czekać
                let fatal = fatal || spotify.is_some() && b.lock().total.is_none();
                let all = tries >= urls.len() as u64;
                if tries > 4 || fatal && all {
                    fail(b, msg);
                    return;
                }
                if all {
                    std::thread::sleep(std::time::Duration::from_millis(400 * tries));
                }
                continue;
            }
        };
        let partial = resp.status().as_u16() == 206;
        let total = total_from(&resp).map(|t| t.saturating_sub(skip));
        let changed = {
            let mut d = b.lock();
            // odświeżony link może dać inny format; doklejenie go do bufora dałoby śmieci w dźwięku
            let changed = matches!((d.total, total), (Some(k), Some(t)) if k != t);
            if d.mime.is_empty() {
                d.mime = resp
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
            }
            if !partial {
                from = 0;
            }
            if d.total.is_none() {
                if let Some(t) = total {
                    d.total = Some(t);
                    match Store::sized(t) {
                        Some(s) => d.bytes = s,
                        None => d.err = Some("no room for the audio buffer".into()),
                    }
                }
            }
            d.cursor = from;
            changed
        };
        if changed {
            fail(b, "stream changed size".into());
            return;
        }
        if b.lock().err.is_some() {
            b.cv.notify_all();
            return;
        }
        let began = std::time::Instant::now();
        match pump(b, resp, from, live) {
            Pump::Again(at) => {
                tries = 0;
                from = at;
            }
            Pump::Broken(at) => {
                // limit prób dotyczy zerwań bez postępu; zerwane, ale płynące pobieranie liczy od nowa
                // stacja, która co chwilę oddaje parę sekund i się rozłącza, też ma się kiedyś poddać
                let flows = at > from && (!live || began.elapsed().as_secs() >= 10);
                tries = if flows { 1 } else { tries + 1 };
                from = at;
                if tries > 5 {
                    fail(b, "connection dropped".into());
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
        }
    }
}

enum Pump {
    Again(u64),
    Broken(u64),
}

fn pump(b: &Buf, mut resp: reqwest::blocking::Response, start: u64, live: bool) -> Pump {
    let mut chunk = vec![0u8; 64 * 1024];
    let mut at = start;
    loop {
        if b.cancelled() {
            return Pump::Again(at);
        }
        match resp.read(&mut chunk) {
            Ok(0) if live => return Pump::Broken(at),
            Ok(0) => {
                let mut d = b.lock();
                if d.total.is_none() {
                    d.total = Some(at);
                    d.done = true;
                }
                return Pump::Again(at);
            }
            Ok(n) => {
                let mut d = b.lock();
                let n64 = n as u64;
                match d.total {
                    Some(t) => {
                        let end = (at + n64).min(t);
                        let len = (end - at) as usize;
                        if let Err(e) = d.bytes.put(at, &chunk[..len]) {
                            d.err = Some(e.to_string());
                            drop(d);
                            b.cv.notify_all();
                            return Pump::Again(at);
                        }
                        d.mark(at, end);
                    }
                    None => {
                        let e0 = d.bytes.len();
                        if let Err(e) = d.bytes.put(e0, &chunk[..n]) {
                            d.err = Some(e.to_string());
                            drop(d);
                            b.cv.notify_all();
                            return Pump::Again(at);
                        }
                        let e = d.bytes.len();
                        d.filled = vec![(0, e)];
                    }
                }
                at += n64;
                d.cursor = at;
                let jump = d.want.is_some();
                let overlap = d.total.is_some() && d.has(at).is_some();
                let done = d.done;
                drop(d);
                b.cv.notify_all();
                if jump || overlap || done {
                    return Pump::Again(at);
                }
            }
            Err(_) => return Pump::Broken(at),
        }
    }
}

pub struct Reader {
    buf: Arc<Buf>,
    pos: u64,
}

impl Reader {
    pub fn new(buf: Arc<Buf>) -> Self {
        Reader { buf, pos: 0 }
    }
}

impl Read for Reader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.buf.read_at(self.pos, out)?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Reader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let p = match to {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::Current(d) => self.pos as i64 + d,
            SeekFrom::End(d) => {
                let len = self
                    .buf
                    .len()
                    .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "unknown length"))?;
                len as i64 + d
            }
        };
        if p < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "negative seek"));
        }
        self.pos = p as u64;
        Ok(self.pos)
    }
}

impl symphonia::core::io::MediaSource for Reader {
    fn is_seekable(&self) -> bool {
        self.buf.len().is_some()
    }

    fn byte_len(&self) -> Option<u64> {
        self.buf.len()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn reader_seeks_and_reads_from_memory() {
        let b = Buf::from_bytes((0u8..=255).collect(), "audio/webm");
        let mut r = Reader::new(b.clone());
        let mut x = [0u8; 4];
        r.seek(SeekFrom::Start(10)).unwrap();
        r.read_exact(&mut x).unwrap();
        assert_eq!(x, [10, 11, 12, 13]);
        r.seek(SeekFrom::End(-2)).unwrap();
        assert_eq!(r.read(&mut x).unwrap(), 2);
        assert_eq!(r.read(&mut x).unwrap(), 0);
        assert_eq!(b.mime(), "audio/webm");
    }

    #[test]
    fn cancel_wakes_a_blocked_read() {
        let b = Arc::new(Buf::default());
        let b2 = b.clone();
        let t = std::thread::spawn(move || {
            let mut r = Reader::new(b2);
            let mut x = [0u8; 4];
            r.read(&mut x).is_err()
        });
        std::thread::sleep(Duration::from_millis(50));
        b.cancel();
        assert!(t.join().unwrap());
    }

    #[test]
    fn interrupt_wakes_only_a_waiting_read() {
        let b = Arc::new(Buf::default());
        let b2 = b.clone();
        let t = std::thread::spawn(move || b2.read_at(0, &mut [0u8; 4]));
        while !t.is_finished() {
            b.interrupt();
            std::thread::sleep(Duration::from_millis(10));
        }
        let e = t.join().unwrap().unwrap_err();
        assert!(preempted(&e) && !b.cancelled());
        let full = Buf::from_bytes(vec![1, 2, 3, 4], "audio/webm");
        full.interrupt();
        let mut x = [0u8; 4];
        assert_eq!(full.read_at(0, &mut x).unwrap(), 4);
        assert_eq!(x, [1, 2, 3, 4]);
    }

    pub fn slow_server(body: Vec<u8>) -> String {
        use std::io::{BufRead, BufReader, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let body = Arc::new(body);
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let body = body.clone();
                std::thread::spawn(move || {
                    let mut r = BufReader::new(c.try_clone().unwrap());
                    let mut from = 0usize;
                    loop {
                        let mut line = String::new();
                        if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                            break;
                        }
                        if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                            from = v.trim().trim_end_matches('-').parse().unwrap_or(0);
                        }
                    }
                    let mut c = c;
                    let n = body.len();
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/webm\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{n}\r\n\r\n",
                        n - from,
                        n - 1
                    );
                    if c.write_all(head.as_bytes()).is_err() {
                        return;
                    }
                    for part in body[from..].chunks(16 * 1024) {
                        if c.write_all(part).is_err() {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                });
            }
        });
        format!("http://127.0.0.1:{port}/a")
    }

    #[test]
    fn a_station_that_hangs_up_is_called_again_and_a_song_just_ends() {
        use std::io::{BufRead, BufReader, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let r = BufReader::new(c.try_clone().unwrap());
                let _ = r.lines().map_while(Result::ok).find(|l| l.is_empty());
                let _ = c.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
                let _ = c.write_all(&[7; 1000]);
            }
        });
        let song = open(&format!("http://{at}/live/x/aaaaaaaaaaa"));
        song.wait_header().unwrap();
        assert_eq!(song.progress(), (1000, Some(1000)));
        let station = open(&format!("http://{at}/live/x/aaaaaaaaaaR"));
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while station.progress().0 < 3000 && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        let (have, total) = station.progress();
        assert!(have >= 3000 && total.is_none(), "{have} {total:?}");
        station.cancel();
    }

    #[test]
    fn far_read_jumps_instead_of_waiting() {
        let body: Vec<u8> = (0..4_000_000u32).map(|i| (i % 251) as u8).collect();
        let url = slow_server(body.clone());
        let b = open(&url);
        b.wait_header().unwrap();
        assert_eq!(b.mime(), "audio/webm");
        let mut r = Reader::new(b.clone());
        let t = std::time::Instant::now();
        r.seek(SeekFrom::Start(3_500_000)).unwrap();
        let mut x = [0u8; 1000];
        r.read_exact(&mut x).unwrap();
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
        assert_eq!(&x[..], &body[3_500_000..3_501_000]);
        r.seek(SeekFrom::Start(100)).unwrap();
        r.read_exact(&mut x).unwrap();
        assert_eq!(&x[..], &body[100..1100]);
        r.seek(SeekFrom::End(-10)).unwrap();
        let mut y = Vec::new();
        r.read_to_end(&mut y).unwrap();
        assert_eq!(&y[..], &body[body.len() - 10..]);
        b.cancel();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_spotify_file_decodes_and_never_lies_open_on_disk() {
        use crate::spotify_source as spotify;
        let _one = spotify::tests::ONE.lock().await;
        let plain = include_bytes!("../../tests/fixtures/surround51.ogg").to_vec();
        let sealed = spotify::tests::sealed(&plain);
        // pierwszy adres nie działa, więc plik przychodzi z drugiego
        let urls = vec!["nope://a".into(), slow_server(sealed.clone())];
        let key = spotify::tests::KEY;
        let track = move || spotify::Track {
            key,
            urls: urls.clone(),
        };
        spotify::tests::signed_in(move |_| Ok(track())).await;
        let row = serde_json::json!({ "id": "dQw4w9WgXcQ", "spotify": "spotify:track:a" });
        let url = spotify::url(&row).await.unwrap();
        let of = url.clone();
        let check = move || {
            let b = open(&of);
            b.wait_header().unwrap();
            let s = super::super::decode::Session::open(b.clone(), 0, 0, 1.0, 48000);
            assert!((s.unwrap().duration().unwrap() - 1.0).abs() < 0.1);
            let mut r = Reader::new(b.clone());
            r.seek(SeekFrom::Start(5000)).unwrap();
            let mut x = [0u8; 1000];
            r.read_exact(&mut x).unwrap();
            assert_eq!(x[..], plain[5000..6000], "decrypted after a seek");
            let mut all = Vec::new();
            Reader::new(b.fork().unwrap())
                .read_to_end(&mut all)
                .unwrap();
            assert_eq!(all, plain, "a copy keeps the key");
            b.lock().bytes.get(5000, &mut x).unwrap();
            assert_eq!(x[..], sealed[5000 + spotify::HEAD as usize..][..1000]);
        };
        crate::rt::spawn_blocking(check).await.unwrap();
        spotify::sign_out();
        let t = std::time::Instant::now();
        let failed = move || open(&url).wait_header().is_err();
        assert!(crate::rt::spawn_blocking(failed).await.unwrap());
        assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
    }

    #[test]
    fn fork_reads_on_after_the_original_is_cancelled() {
        let body: Vec<u8> = (0..300_000u32).map(|i| (i % 239) as u8).collect();
        let b = Buf::from_bytes(body.clone(), "audio/webm");
        let f = b.fork().unwrap();
        b.cancel();
        assert!(b.fork().is_none(), "cancelled buffer is not copied");
        assert_eq!(f.mime(), "audio/webm");
        let mut r = Reader::new(f);
        let mut all = Vec::new();
        r.read_to_end(&mut all).unwrap();
        assert_eq!(all, body);
        assert!(
            Buf::default().fork().is_none(),
            "unfinished download is not copied"
        );
    }

    #[test]
    fn spooled_download_reads_back_from_disk() {
        let dir = std::env::temp_dir().join(format!("zspool-{}", std::process::id()));
        set_spool_dir(dir.clone());
        let body: Vec<u8> = (0..1_500_000u32).map(|i| (i % 241) as u8).collect();
        let b = open(&slow_server(body.clone()));
        b.wait_header().unwrap();
        let mut r = Reader::new(b.clone());
        r.seek(SeekFrom::Start(1_200_000)).unwrap();
        let mut x = [0u8; 5000];
        r.read_exact(&mut x).unwrap();
        assert_eq!(&x[..], &body[1_200_000..1_205_000]);
        assert!(matches!(b.lock().bytes, Store::Disk(..)));
        r.seek(SeekFrom::Start(0)).unwrap();
        let mut all = Vec::new();
        r.read_to_end(&mut all).unwrap();
        assert_eq!(all, body);
        let f = b.fork().unwrap();
        b.cancel();
        let mut r2 = Reader::new(f.clone());
        r2.seek(SeekFrom::Start(700_000)).unwrap();
        r2.read_exact(&mut x).unwrap();
        assert_eq!(
            &x[..],
            &body[700_000..705_000],
            "fork reads the same spool file"
        );
        drop((r2, f));
        drop(r);
        drop(b);
        let left = || std::fs::read_dir(&dir).map(|d| d.count()).unwrap_or(0);
        let t = std::time::Instant::now();
        while left() > 0 && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(left(), 0, "spool file goes away");
    }
}
