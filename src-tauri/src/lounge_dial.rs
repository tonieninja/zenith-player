//! Ogłaszanie Zenitha w sieci domowej przez DIAL, żeby telefon widział go w „Przesyłaj” bez przepisywania kodu.

use axum::extract::{ConnectInfo, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use tokio::sync::mpsc;

const SERVICE: &str = "urn:dial-multiscreen-org:service:dial:1";
const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);

#[derive(Default)]
pub(crate) struct Dial {
    tasks: Vec<tokio::task::AbortHandle>,
    asked: Option<mpsc::Receiver<&'static str>>,
}

impl Drop for Dial {
    fn drop(&mut self) {
        for t in &self.tasks {
            t.abort();
        }
    }
}

struct Http {
    device: String,
    ask: mpsc::Sender<&'static str>,
}

impl Dial {
    /// Raz na uruchomienie; bez zgody zapory zostaje parowanie kodem, więc błąd niczego nie przerywa.
    pub async fn announce(&mut self, device: &str) {
        if self.asked.is_some() {
            return;
        }
        let (ask, asked) = mpsc::channel(4);
        self.asked = Some(asked);
        if let Err(e) = self.open(device, ask).await {
            crate::diag::warn(format!("[lounge] dial: {e}"));
        }
    }

    async fn open(&mut self, device: &str, ask: mpsc::Sender<&'static str>) -> Result<(), String> {
        let l = tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).await;
        let l = l.map_err(|e| e.to_string())?;
        let port = l.local_addr().map_err(|e| e.to_string())?.port();
        let ssdp = ssdp_socket().map_err(|e| format!("ssdp: {e}"))?;
        let app = axum::Router::new()
            .route("/dd.xml", axum::routing::get(about))
            .route("/apps/YouTube", axum::routing::get(app_state).post(launch))
            .layer(axum::extract::DefaultBodyLimit::max(4096))
            .with_state(Arc::new(Http {
                device: device.into(),
                ask,
            }));
        let app = app.into_make_service_with_connect_info::<SocketAddr>();
        let web = tokio::spawn(async move {
            let _ = axum::serve(l, app).await;
        });
        let udp = tokio::spawn(respond(ssdp, port, device.to_string()));
        self.tasks.extend([web.abort_handle(), udp.abort_handle()]);
        Ok(())
    }

    /// Czeka, aż telefon z sieci domowej poprosi o swój rodzaj aplikacji.
    pub async fn wanted(&mut self) -> &'static str {
        if let Some(r) = self.asked.as_mut() {
            if let Some(theme) = r.recv().await {
                return theme;
            }
        }
        std::future::pending().await
    }
}

fn ssdp_socket() -> std::io::Result<tokio::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    // port 1900 zajmuje też usługa systemowa, a multicast dostają wszyscy, którzy go dzielą
    s.set_reuse_address(true)?;
    #[cfg(unix)]
    s.set_reuse_port(true)?;
    s.set_nonblocking(true)?;
    s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, 1900)).into())?;
    let mut joined = false;
    for card in if_addrs::get_if_addrs().unwrap_or_default() {
        if let IpAddr::V4(ip) = card.ip() {
            joined |= !card.is_loopback() && s.join_multicast_v4(&GROUP, &ip).is_ok();
        }
    }
    if !joined {
        s.join_multicast_v4(&GROUP, &Ipv4Addr::UNSPECIFIED)?;
    }
    tokio::net::UdpSocket::from_std(UdpSocket::from(s))
}

/// Czy pakiet szuka telewizora z YouTube.
fn searches(packet: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(packet) else {
        return false;
    };
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("");
    first.starts_with("M-SEARCH ")
        && lines.any(|l| {
            l.split_once(':').is_some_and(|(k, v)| {
                k.trim().eq_ignore_ascii_case("st") && matches!(v.trim(), SERVICE | "ssdp:all")
            })
        })
}

fn at_home(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v4) if v4.is_private() || v4.is_link_local() || v4.is_loopback())
}

async fn respond(s: tokio::net::UdpSocket, port: u16, device: String) {
    let mut buf = [0u8; 2048];
    loop {
        // błąd odbioru to zwykle ICMP po odpowiedzi do telefonu, którego już nie ma
        let Ok((n, from)) = s.recv_from(&mut buf).await else {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            continue;
        };
        if !at_home(from.ip()) || !searches(&buf[..n]) {
            continue;
        }
        let Some(ip) = crate::renderer::share::toward(from.ip()) else {
            continue;
        };
        let msg = format!(
            "HTTP/1.1 200 OK\r\nLOCATION: http://{ip}:{port}/dd.xml\r\nCACHE-CONTROL: max-age=1800\r\nEXT:\r\n\
             BOOTID.UPNP.ORG: 1\r\nSERVER: Zenith/1 UPnP/1.1 Zenith/1\r\nST: {SERVICE}\r\nUSN: uuid:{device}::{SERVICE}\r\n\r\n"
        );
        let _ = s.send_to(msg.as_bytes(), from).await;
    }
}

/// Strona w przeglądarce zawsze wysyła Origin; DIAL każe wpuszczać tylko strony samego YouTube.
fn allowed(from: SocketAddr, h: &HeaderMap) -> bool {
    let ours = |o: &str| {
        let host = o.strip_prefix("https://").unwrap_or("");
        host == "youtube.com" || host.ends_with(".youtube.com")
    };
    at_home(from.ip())
        && h.get(header::ORIGIN)
            .is_none_or(|o| o.to_str().is_ok_and(ours))
}

fn xml(body: String) -> Response {
    (
        [(header::CONTENT_TYPE, "text/xml; charset=\"utf-8\"")],
        body,
    )
        .into_response()
}

async fn about(
    State(s): State<Arc<Http>>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    h: HeaderMap,
) -> Result<Response, StatusCode> {
    if !allowed(from, &h) {
        return Err(StatusCode::FORBIDDEN);
    }
    let host = h
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<SocketAddr>().ok());
    // tylko adres liczbowy: nazwa w Host to strona, która podpięła swoją domenę pod ten komputer
    let host = host.ok_or(StatusCode::FORBIDDEN)?;
    let name = crate::lounge::NAME;
    let mut r = xml(format!(
        "<?xml version=\"1.0\"?><root xmlns=\"urn:schemas-upnp-org:device-1-0\"><specVersion><major>1</major>\
         <minor>0</minor></specVersion><device><deviceType>urn:schemas-upnp-org:device:tvdevice:1</deviceType>\
         <friendlyName>{name}</friendlyName><manufacturer>{name}</manufacturer><modelName>{name}</modelName>\
         <UDN>uuid:{}</UDN></device></root>",
        s.device
    ));
    if let Ok(v) = format!("http://{host}/apps").parse() {
        r.headers_mut().insert("Application-URL", v);
    }
    Ok(r)
}

async fn app_state(
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    h: HeaderMap,
) -> Result<Response, StatusCode> {
    if !allowed(from, &h) {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(xml(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><service xmlns=\"urn:dial-multiscreen-org:schemas:dial\" dialVer=\"2.1\">\
         <name>YouTube</name><options allowStop=\"false\"/><state>running</state></service>"
            .into(),
    ))
}

/// Kod parowania i motyw aplikacji z „pairingCode=…&theme=…&topic=…”; YouTube Music podaje się czasem za YouTube.
fn launch_of(body: &str) -> Option<(String, &'static str)> {
    let q: std::collections::HashMap<_, _> = url::form_urlencoded::parse(body.as_bytes()).collect();
    let code = q.get("pairingCode")?;
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
    if code.is_empty() || code.len() > 100 || !code.bytes().all(plain) {
        return None;
    }
    let is = |k: &str, v: &str| q.get(k).is_some_and(|x| x == v);
    let music = is("topic", "music") || !is("theme", "cl");
    Some((code.to_string(), if music { "m" } else { "cl" }))
}

async fn launch(
    State(s): State<Arc<Http>>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    body: String,
) -> Result<Response, StatusCode> {
    if !allowed(from, &h) {
        return Err(StatusCode::FORBIDDEN);
    }
    let (code, theme) = launch_of(&body).ok_or(StatusCode::BAD_REQUEST)?;
    let _ = s.ask.try_send(theme);
    crate::lounge::register(&code).await.map_err(|e| {
        crate::diag::warn(format!("[lounge] pairing: {e}"));
        StatusCode::SERVICE_UNAVAILABLE
    })?;
    let host = h
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let run = format!("http://{host}/apps/YouTube/run");
    Ok((StatusCode::CREATED, [(header::LOCATION, run)]).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_search_is_told_apart_from_other_traffic() {
        let ask = |st: &str| {
            format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nSt:{st}\r\n\r\n")
        };
        assert!(searches(ask(SERVICE).as_bytes()));
        assert!(searches(ask(" ssdp:all").as_bytes()));
        assert!(!searches(ask("upnp:rootdevice").as_bytes()));
        assert!(!searches(
            ask(SERVICE).replace("M-SEARCH", "NOTIFY").as_bytes()
        ));
        assert!(at_home([192, 168, 1, 4].into()) && !at_home([8, 8, 8, 8].into()));
    }

    #[test]
    fn web_pages_cannot_start_a_session() {
        let home = SocketAddr::from(([192, 168, 1, 4], 5000));
        let with = |o: &str| HeaderMap::from_iter([(header::ORIGIN, o.parse().unwrap())]);
        assert!(allowed(home, &HeaderMap::new()));
        assert!(allowed(home, &with("https://music.youtube.com")));
        for bad in [
            "https://zlo.example",
            "https://notyoutube.com",
            "http://www.youtube.com",
            "null",
        ] {
            assert!(!allowed(home, &with(bad)), "{bad}");
        }
        assert!(!allowed(
            SocketAddr::from(([8, 8, 8, 8], 1)),
            &HeaderMap::new()
        ));
    }

    #[test]
    fn youtube_music_is_known_by_topic_or_theme() {
        let of = |b: &str| launch_of(b).map(|(c, t)| (c, t.to_string()));
        assert_eq!(
            of("dialLaunch=browse&pairingCode=ab-12&theme=cl&topic=music"),
            Some(("ab-12".into(), "m".into()))
        );
        assert_eq!(
            of("pairingCode=ab&theme=m"),
            Some(("ab".into(), "m".into()))
        );
        assert_eq!(
            of("pairingCode=ab&theme=cl"),
            Some(("ab".into(), "cl".into()))
        );
        assert_eq!(of("theme=m"), None);
        assert_eq!(of("pairingCode=a%0Ab"), None);
    }
}
