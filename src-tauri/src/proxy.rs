//! Własne proxy użytkownika. Rust i okna idą przez lokalny przekaźnik, a tylko on zna adres i hasło serwera:
//! WebView nie umie zalogować się do SOCKS5, a klienci HTTP czytają proxy raz, przy tworzeniu.
use std::io;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

use serde::Serialize;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MASK: &str = "•••";
const MAX_HEAD: usize = 64 << 10;
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// Adres, którym zapis ustawienia sprawdza serwer.
const PROBE: (&str, u16) = ("music.youtube.com", 443);
// urządzenia w domu (Chromecast, DLNA, własny serwer) nie są widoczne z drugiej strony proxy
pub const DIRECT: &str =
    "localhost,127.0.0.0/8,::1,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16,169.254.0.0/16,fc00::/7,fe80::/10,local";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Http,
    Https,
    Socks5,
}

#[derive(Clone, PartialEq, Debug)]
struct Upstream {
    kind: Kind,
    host: String,
    port: u16,
    login: Option<(String, String)>,
}

static FILE: OnceLock<PathBuf> = OnceLock::new();
static PORT: OnceLock<u16> = OnceLock::new();
static UPSTREAM: RwLock<Option<Upstream>> = RwLock::new(None);

fn upstream() -> Option<Upstream> {
    UPSTREAM.read().unwrap_or_else(|p| p.into_inner()).clone()
}

fn set_upstream(up: Option<Upstream>) {
    *UPSTREAM.write().unwrap_or_else(|p| p.into_inner()) = up;
}

fn parse(text: &str) -> Option<Upstream> {
    let text = text.trim();
    let full = match text.contains("://") {
        true => text.to_string(),
        false => format!("http://{text}"),
    };
    let url = url::Url::parse(&full).ok()?;
    let (kind, port) = match url.scheme() {
        "http" => (Kind::Http, 80),
        "https" => (Kind::Https, 443),
        "socks5" | "socks5h" => (Kind::Socks5, 1080),
        _ => return None,
    };
    let host = url.host_str()?.trim_matches(['[', ']']).to_string();
    let part = |s: &str| crate::m3u::percent_decode(s);
    Some(Upstream {
        kind,
        host,
        port: url.port().unwrap_or(port),
        login: (!url.username().is_empty())
            .then(|| (part(url.username()), part(url.password().unwrap_or("")))),
    })
}

trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}
type Conn = Box<dyn Stream>;

fn refused(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionRefused, why)
}

fn bad_login() -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, "proxy login rejected")
}

fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Połączenie z celem przez serwer użytkownika; nazwę zamienia na adres tamta strona, więc DNS nie wycieka.
async fn open(up: Option<&Upstream>, host: &str, port: u16) -> io::Result<Conn> {
    let Some(up) = up.filter(|_| !is_loopback(host)) else {
        return Ok(Box::new(TcpStream::connect((host, port)).await?));
    };
    let tcp = TcpStream::connect((up.host.as_str(), up.port)).await?;
    tcp.set_nodelay(true)?;
    let mut conn: Conn = match up.kind {
        Kind::Https => Box::new(tls(tcp, &up.host).await?),
        _ => Box::new(tcp),
    };
    match up.kind {
        Kind::Socks5 => socks5(&mut conn, up.login.as_ref(), host, port).await?,
        _ => http_connect(&mut conn, up.login.as_ref(), host, port).await?,
    }
    Ok(conn)
}

async fn open_in_time(up: Option<&Upstream>, host: &str, port: u16) -> io::Result<Conn> {
    tokio::time::timeout(OPEN_TIMEOUT, open(up, host, port))
        .await
        .map_err(|_| io::ErrorKind::TimedOut)?
}

async fn tls(tcp: TcpStream, host: &str) -> io::Result<impl Stream> {
    static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    let config = CONFIG.get_or_init(|| {
        let mut roots = rustls::RootCertStore::empty();
        roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(crate::cast::provider()))
            .with_safe_default_protocol_versions()
            .expect("ring supports the default protocol versions")
            .with_root_certificates(roots)
            .with_no_client_auth();
        Arc::new(config)
    });
    let name = rustls::pki_types::ServerName::try_from(host.to_string())
        .map_err(|_| refused("bad proxy host name"))?;
    tokio_rustls::TlsConnector::from(config.clone())
        .connect(name, tcp)
        .await
}

fn authority(host: &str, port: u16) -> String {
    match host.contains(':') {
        true => format!("[{host}]:{port}"),
        false => format!("{host}:{port}"),
    }
}

async fn http_connect(
    c: &mut Conn,
    login: Option<&(String, String)>,
    host: &str,
    port: u16,
) -> io::Result<()> {
    use base64::Engine;
    let to = authority(host, port);
    let mut ask = format!("CONNECT {to} HTTP/1.1\r\nHost: {to}\r\n");
    if let Some((user, pass)) = login {
        let token = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
        ask += &format!("Proxy-Authorization: Basic {token}\r\n");
    }
    ask += "\r\n";
    c.write_all(ask.as_bytes()).await?;
    let (head, _) = read_head(c, 1).await?;
    let status = head.split(' ').nth(1).unwrap_or_default();
    match status {
        "407" => Err(bad_login()),
        s if s.starts_with('2') => Ok(()),
        s => Err(refused(&format!("proxy answered {s}"))),
    }
}

async fn socks5(
    c: &mut Conn,
    login: Option<&(String, String)>,
    host: &str,
    port: u16,
) -> io::Result<()> {
    let short = |s: &str| u8::try_from(s.len()).map_err(|_| refused("name too long"));
    let offer: &[u8] = if login.is_some() {
        &[5, 2, 0, 2]
    } else {
        &[5, 1, 0]
    };
    c.write_all(offer).await?;
    let mut two = [0; 2];
    c.read_exact(&mut two).await?;
    match (two, login) {
        ([5, 0], _) => {}
        ([5, 2], Some((user, pass))) => {
            let mut ask = vec![1, short(user)?];
            ask.extend(user.as_bytes());
            ask.push(short(pass)?);
            ask.extend(pass.as_bytes());
            c.write_all(&ask).await?;
            c.read_exact(&mut two).await?;
            if two[1] != 0 {
                return Err(bad_login());
            }
        }
        ([5, _], _) => return Err(bad_login()),
        _ => return Err(refused("not a SOCKS5 server")),
    }
    let mut ask = vec![5, 1, 0];
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            ask.push(1);
            ask.extend(ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            ask.push(4);
            ask.extend(ip.octets());
        }
        Err(_) => {
            ask.extend([3, short(host)?]);
            ask.extend(host.as_bytes());
        }
    }
    ask.extend(port.to_be_bytes());
    c.write_all(&ask).await?;
    let mut head = [0; 4];
    c.read_exact(&mut head).await?;
    if head[1] != 0 {
        return Err(refused(&format!("proxy answered {}", head[1])));
    }
    let addr = match head[3] {
        1 => 4,
        4 => 16,
        _ => c.read_u8().await? as usize,
    };
    let mut rest = vec![0; addr + 2];
    c.read_exact(&mut rest).await?;
    Ok(())
}

/// Nagłówek HTTP i to, co przyszło za nim; `step` 1 nie zabiera ani bajtu z tego, co po nagłówku.
async fn read_head(c: &mut (impl AsyncRead + Unpin), step: usize) -> io::Result<(String, Vec<u8>)> {
    let mut buf = Vec::new();
    let mut chunk = vec![0; step];
    loop {
        let n = c.read(&mut chunk).await?;
        if n == 0 || buf.len() > MAX_HEAD {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let from = buf.len().saturating_sub(3);
        buf.extend_from_slice(&chunk[..n]);
        if let Some(at) = buf[from..].windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = buf.split_off(from + at + 4);
            return Ok((String::from_utf8_lossy(&buf).into_owned(), rest));
        }
    }
}

/// Cel zapytania i początek do wysłania dalej; przy CONNECT nic, bo dalej idzie już samo szyfrowane połączenie.
fn route(head: &str) -> Option<(String, u16, Option<String>)> {
    let (first, rest) = head.split_once("\r\n")?;
    let mut words = first.split(' ');
    let (method, target, version) = (words.next()?, words.next()?, words.next()?);
    if method == "CONNECT" {
        let (host, port) = target.rsplit_once(':')?;
        let host = host.trim_matches(['[', ']']).to_string();
        return Some((host, port.parse().ok()?, None));
    }
    // zwykła strona z przeglądarki pyta samą ścieżką; pełny adres podaje tylko ktoś, kto chce proxy
    let url = url::Url::parse(target)
        .ok()
        .filter(|u| u.scheme() == "http")?;
    let host = url.host_str()?.trim_matches(['[', ']']).to_string();
    let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
    let mut out = format!("{method} {path} {version}\r\n");
    for line in rest.lines().filter(|l| !l.is_empty()) {
        let name = line
            .split(':')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if name != "connection" && !name.starts_with("proxy-") {
            out += line;
            out += "\r\n";
        }
    }
    // kolejne zapytanie tym samym połączeniem mogłoby iść do innego serwera
    out += "Connection: close\r\n\r\n";
    Some((host, url.port().unwrap_or(80), Some(out)))
}

async fn serve(mut client: TcpStream) -> io::Result<()> {
    client.set_nodelay(true)?;
    let (head, rest) = read_head(&mut client, 4096).await?;
    let Some((host, port, forward)) = route(&head) else {
        let no = b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        return client.write_all(no).await;
    };
    let mut far = match open_in_time(upstream().as_ref(), &host, port).await {
        Ok(far) => far,
        Err(e) => {
            crate::diag::debug(format!("[zenith] proxy cannot open {host}:{port}: {e}"));
            let no = b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            return client.write_all(no).await;
        }
    };
    match forward {
        Some(head) => far.write_all(head.as_bytes()).await?,
        None => {
            let yes = b"HTTP/1.1 200 Connection established\r\n\r\n";
            client.write_all(yes).await?;
        }
    }
    far.write_all(&rest).await?;
    tokio::io::copy_bidirectional(&mut client, &mut far).await?;
    Ok(())
}

fn listen() -> io::Result<u16> {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    l.set_nonblocking(true)?;
    let port = l.local_addr()?.port();
    crate::rt::spawn(async move {
        let Ok(l) = TcpListener::from_std(l) else {
            return;
        };
        loop {
            match l.accept().await {
                Ok((c, _)) => {
                    crate::rt::spawn(serve(c));
                }
                // wyczerpane uchwyty: bez przerwy pętla zajęłaby cały rdzeń
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            }
        }
    });
    Ok(port)
}

/// Przed pierwszym klientem HTTP i pierwszym oknem, bo obaj biorą proxy tylko raz.
pub fn init(identifier: &str) {
    let Some(file) = crate::safe_mode::data_dir().map(|d| d.join(identifier).join("proxy.json"))
    else {
        return;
    };
    let _ = FILE.set(file);
    let up = match saved() {
        Ok(None) => return,
        Ok(Some(a)) => parse(&a),
        Err(e) => {
            crate::diag::error(format!("[zenith] saved proxy not read: {e}"));
            None
        }
    };
    // nieczytelny zapis to nie brak proxy; połączenie wprost zdradziłoby adres, więc nie wychodzi nic
    let up = up.unwrap_or(Upstream {
        kind: Kind::Http,
        host: "127.0.0.1".into(),
        port: 1,
        login: None,
    });
    match listen() {
        Ok(port) => {
            set_upstream(Some(up));
            let _ = PORT.set(port);
            for name in ["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY"] {
                for name in [name.to_string(), name.to_ascii_lowercase()] {
                    std::env::set_var(name, format!("http://127.0.0.1:{port}"));
                }
            }
            std::env::set_var("NO_PROXY", DIRECT);
            std::env::set_var("no_proxy", DIRECT);
            crate::diag::log("[zenith] using the proxy from settings".into());
        }
        Err(e) => crate::diag::error(format!("[zenith] proxy relay failed: {e}")),
    }
}

/// Adres przekaźnika dla okien; None bez własnego proxy.
pub fn url() -> Option<tauri::Url> {
    PORT.get()
        .and_then(|p| format!("http://127.0.0.1:{p}").parse().ok())
}

/// Adres proxy dla WebView okna natywnego (bez Tauri).
pub fn url_text() -> Option<String> {
    url().map(|u| u.to_string())
}

/// Na macOS WebView przyjmuje proxy dopiero od wersji 14, więc tam okna idą ustawieniami systemu.
pub fn through<'a, R: tauri::Runtime, M: tauri::Manager<R>>(
    b: tauri::WebviewWindowBuilder<'a, R, M>,
) -> tauri::WebviewWindowBuilder<'a, R, M> {
    match url().filter(|_| !cfg!(target_os = "macos")) {
        Some(u) => b.proxy_url(u),
        None => b,
    }
}

fn saved() -> Result<Option<String>, String> {
    let file = FILE.get().ok_or("no data dir")?;
    if !file.exists() {
        return Ok(None);
    }
    let (json, _) = crate::secret_store::read_session(file)?;
    serde_json::from_str(&json).map_err(|e| e.to_string())
}

fn password_at(address: &str) -> Option<std::ops::Range<usize>> {
    let from = address.find("://").map_or(0, |i| i + 3);
    let at = from + address[from..].rfind('@')?;
    let colon = from + address[from..at].find(':')?;
    Some(colon + 1..at)
}

fn masked(address: &str) -> String {
    let mut out = address.to_string();
    if let Some(range) = password_at(address) {
        out.replace_range(range, MASK);
    }
    out
}

/// Adres z okna; nietknięte hasło wraca jako kropki, więc prawdziwe bierze z zapisu.
fn unmasked(address: &str, saved: Option<&str>) -> String {
    let mut out = address.trim().to_string();
    let old = saved.and_then(|s| Some(&s[password_at(s)?]));
    if let (Some(range), Some(old)) = (password_at(&out).filter(|r| &out[r.clone()] == MASK), old) {
        out.replace_range(range, old);
    }
    out
}

/// Zapisany adres z zakrytym hasłem; pusty przy wyłączonym proxy, błąd „unreadable” przy zapisie nie do odczytania.
#[tauri::command(async)]
pub fn proxy_get(webview: tauri::Webview) -> Result<String, String> {
    crate::auth_store::main_window_only(&webview)?;
    get_native()
}

/// `proxy_get` dla okna natywnego, które nie ma widoku do sprawdzenia.
pub fn get_native() -> Result<String, String> {
    let a = saved().map_err(|_| "unreadable")?;
    Ok(a.map(|a| masked(&a)).unwrap_or_default())
}

#[derive(Serialize)]
pub struct Applied {
    pub address: String,
    /// Klienci i okna z tego uruchomienia powstały bez przekaźnika.
    pub restart: bool,
}

/// Zapisuje dopiero działające proxy; pusty adres je wyłącza. Błąd to „address”, „login” albo „connect”.
#[tauri::command]
pub async fn proxy_set(webview: tauri::Webview, address: String) -> Result<Applied, String> {
    crate::auth_store::main_window_only(&webview)?;
    set_native(address).await
}

/// `proxy_set` dla okna natywnego.
pub async fn set_native(address: String) -> Result<Applied, String> {
    let file = FILE.get().ok_or("no data dir")?;
    let address =
        crate::rt::spawn_blocking(move || unmasked(&address, saved().ok().flatten().as_deref()))
            .await
            .map_err(|e| e.to_string())?;
    if address.is_empty() {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
        set_upstream(None);
        return Ok(Applied {
            address,
            restart: false,
        });
    }
    let up = parse(&address).ok_or("address")?;
    if let Err(e) = open_in_time(Some(&up), PROBE.0, PROBE.1).await {
        crate::diag::warn(format!("[zenith] proxy check failed: {e}"));
        let login = e.kind() == io::ErrorKind::PermissionDenied;
        return Err(if login { "login" } else { "connect" }.into());
    }
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let shown = masked(&address);
    let json = serde_json::to_string(&address).map_err(|e| e.to_string())?;
    crate::secret_store::write_session(file, &json)?;
    set_upstream(Some(up));
    Ok(Applied {
        address: shown,
        restart: PORT.get().is_none(),
    })
}

#[tauri::command]
pub fn app_restart(webview: tauri::Webview) -> Result<(), String> {
    use tauri::Manager;
    crate::auth_store::main_window_only(&webview)?;
    webview.app_handle().request_restart();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up(text: &str) -> Upstream {
        parse(text).unwrap()
    }

    #[test]
    fn addresses_with_and_without_a_scheme_port_and_login() {
        let plain = |kind, host: &str, port| Upstream {
            kind,
            host: host.into(),
            port,
            login: None,
        };
        assert_eq!(up("10.0.0.2:3128"), plain(Kind::Http, "10.0.0.2", 3128));
        assert_eq!(
            up(" https://p.example "),
            plain(Kind::Https, "p.example", 443)
        );
        assert_eq!(up("socks5h://[::1]"), plain(Kind::Socks5, "::1", 1080));
        assert_eq!(
            up("socks5://me:p%40ss:word@host:9050").login,
            Some(("me".into(), "p@ss:word".into()))
        );
        for bad in ["", "socks4://host", "ftp://host", "http://", "a b"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_password_is_hidden_and_comes_back_when_left_alone() {
        let full = "socks5://me:secret@host:1080";
        let shown = masked(full);
        assert_eq!(shown, "socks5://me:•••@host:1080");
        assert_eq!(unmasked(&shown, Some(full)), full);
        assert_eq!(
            unmasked("http://me:•••@other:80", Some(full)),
            "http://me:secret@other:80"
        );
        assert_eq!(
            unmasked("http://me:new@host", Some(full)),
            "http://me:new@host"
        );
        assert_eq!(masked("host:3128"), "host:3128");
        assert_eq!(masked("me:pw@host:3128"), "me:•••@host:3128");
    }

    #[test]
    fn a_plain_request_loses_the_host_and_the_proxy_headers() {
        let head = "GET http://radio.example:8000/live?x=1 HTTP/1.1\r\nHost: radio.example:8000\r\n\
                    Proxy-Connection: keep-alive\r\nConnection: keep-alive\r\nRange: bytes=0-\r\n\r\n";
        let (host, port, out) = route(head).unwrap();
        assert_eq!((host.as_str(), port), ("radio.example", 8000));
        assert_eq!(
            out.unwrap(),
            "GET /live?x=1 HTTP/1.1\r\nHost: radio.example:8000\r\nRange: bytes=0-\r\nConnection: close\r\n\r\n"
        );
        assert_eq!(
            route("CONNECT [::1]:443 HTTP/1.1\r\n\r\n"),
            Some(("::1".into(), 443, None))
        );
        // zapytanie ze strony otwartej w przeglądarce nie może użyć przekaźnika
        assert_eq!(route("GET /x HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"), None);
    }

    /// Udawany serwer proxy: sprawdza powitanie, a potem odsyła „pong” w imieniu celu.
    async fn fake(steps: Vec<(Vec<u8>, Vec<u8>)>) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut c, _) = l.accept().await.unwrap();
            for (want, reply) in steps {
                let mut got = vec![0; want.len()];
                c.read_exact(&mut got).await.unwrap();
                assert_eq!(got, want);
                c.write_all(&reply).await.unwrap();
            }
        });
        port
    }

    async fn ping(up: &Upstream) -> io::Result<String> {
        let mut c = open(Some(up), "song.example", 443).await?;
        c.write_all(b"ping").await?;
        let mut got = [0; 4];
        c.read_exact(&mut got).await?;
        Ok(String::from_utf8_lossy(&got).into())
    }

    fn ask(host: &str) -> Vec<u8> {
        let mut v = vec![5, 1, 0, 3, host.len() as u8];
        v.extend(host.as_bytes());
        v.extend([1, 187]);
        v
    }

    #[tokio::test]
    async fn socks5_with_a_password_lets_the_server_resolve_the_name() {
        let ok = vec![5, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        let port = fake(vec![
            (vec![5, 2, 0, 2], vec![5, 2]),
            (b"\x01\x02me\x02pw".to_vec(), vec![1, 0]),
            (ask("song.example"), ok),
            (b"ping".to_vec(), b"pong".to_vec()),
        ])
        .await;
        let up = up(&format!("socks5://me:pw@127.0.0.1:{port}"));
        assert_eq!(ping(&up).await.unwrap(), "pong");
    }

    #[tokio::test]
    async fn http_connect_sends_the_login_and_reports_a_wrong_one() {
        let hello = b"CONNECT song.example:443 HTTP/1.1\r\nHost: song.example:443\r\nProxy-Authorization: Basic bWU6cHc=\r\n\r\n";
        let go = |reply: &str| vec![(hello.to_vec(), reply.as_bytes().to_vec())];
        let mut good = go("HTTP/1.1 200 OK\r\nX: y\r\n\r\n");
        good.push((b"ping".to_vec(), b"pong".to_vec()));
        let at = |port: u16| up(&format!("http://me:pw@127.0.0.1:{port}"));
        assert_eq!(ping(&at(fake(good).await)).await.unwrap(), "pong");
        let bad = fake(go("HTTP/1.1 407 Proxy Authentication Required\r\n\r\n")).await;
        let e = ping(&at(bad)).await.unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
    }

    // sprawdza naraz przekaźnik, tunel i wyjątki dla sieci domowej tak, jak używa ich reszta aplikacji
    #[tokio::test(flavor = "multi_thread")]
    async fn reqwest_goes_through_the_relay_but_home_addresses_stay_direct() {
        let target = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let to = target.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let (mut c, _) = target.accept().await.unwrap();
                let (head, _) = read_head(&mut c, 1).await.unwrap();
                let body = head.lines().next().unwrap_or_default().to_string();
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                c.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        let relay = listen().unwrap();
        let client = |skip: &str| {
            reqwest::Client::builder()
                .proxy(
                    reqwest::Proxy::all(format!("http://127.0.0.1:{relay}"))
                        .unwrap()
                        .no_proxy(reqwest::NoProxy::from_string(skip)),
                )
                .build()
                .unwrap()
        };
        let get = |c: reqwest::Client, url: String| async move {
            c.get(url).send().await.unwrap().text().await.unwrap()
        };
        assert_eq!(
            get(client(""), format!("http://{to}/a?b=1")).await,
            "GET /a?b=1 HTTP/1.1"
        );
        // 10.255.255.1 nie odpowiada, więc szybki błąd „bez proxy” odróżnia się od 502 z przekaźnika
        let home = client(DIRECT)
            .get("http://10.255.255.1/")
            .timeout(Duration::from_millis(300))
            .send()
            .await;
        assert!(home.is_err_and(|e| e.is_timeout() || e.is_connect()));
    }
}
