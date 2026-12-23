//! Odbiorniki UPnP/DLNA (MediaRenderer): wykrywanie przez SSDP, sterowanie przez SOAP AVTransport i RenderingControl.

use super::{esc, xml_blocks, xml_text, Http, Media, Poll, Renderer, State};
use crate::cast::Device;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant};

const ST: &str = "urn:schemas-upnp-org:device:MediaRenderer:1";
const MAX_RENDERERS: usize = 32;
const MAX_CARDS: usize = 8;

/// Gniazdo na każdą kartę sieciową: związane z jej adresem wysyła multicast właśnie nią, a nie domyślną.
fn sockets() -> Vec<UdpSocket> {
    let cards = if_addrs::get_if_addrs().unwrap_or_default();
    let mut ips: Vec<Ipv4Addr> = cards
        .iter()
        .filter(|c| !c.is_loopback())
        .filter_map(|c| match c.ip() {
            IpAddr::V4(ip) => Some(ip),
            IpAddr::V6(_) => None,
        })
        .take(MAX_CARDS)
        .collect();
    if ips.is_empty() {
        ips.push(Ipv4Addr::UNSPECIFIED);
    }
    ips.into_iter()
        .filter_map(|ip| {
            let s = UdpSocket::bind((ip, 0)).ok()?;
            s.set_nonblocking(true).ok()?;
            Some(s)
        })
        .collect()
}

pub fn discover(wait: Duration) -> Vec<Device> {
    let socks = sockets();
    let msg = format!(
        "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {ST}\r\n\r\n"
    );
    // UDP gubi pakiety, a odbiornik odpowiada na każde zapytanie
    for sock in socks.iter().chain(&socks) {
        let _ = sock.send_to(msg.as_bytes(), (Ipv4Addr::new(239, 255, 255, 250), 1900));
    }
    // reszta czasu zostaje na pobranie opisów
    let end = Instant::now() + wait.saturating_sub(Duration::from_millis(700));
    let mut seen: Vec<(IpAddr, u16, String)> = Vec::new();
    let mut buf = [0u8; 2048];
    while Instant::now() < end {
        let Some((n, from)) = socks.iter().find_map(|s| s.recv_from(&mut buf).ok()) else {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        };
        let Some((port, path)) = ssdp_location(&buf[..n], from.ip()) else {
            continue;
        };
        let new = !seen
            .iter()
            .any(|s| s.0 == from.ip() && s.1 == port && s.2 == path);
        if new && seen.len() < MAX_RENDERERS {
            seen.push((from.ip(), port, path));
        }
    }
    std::thread::scope(|s| {
        let jobs: Vec<_> = seen
            .iter()
            .map(|(ip, port, path)| s.spawn(move || describe(*ip, *port, path)))
            .collect();
        let mut out: Vec<Device> = Vec::new();
        for d in jobs.into_iter().filter_map(|j| j.join().ok().flatten()) {
            if !out.iter().any(|o| o.id == d.id) {
                out.push(d);
            }
        }
        out
    })
}

// opis musi leżeć na adresie, który odpowiedział, inaczej obcy pakiet kazałby nam pytać dowolny serwer
fn ssdp_location(packet: &[u8], from: IpAddr) -> Option<(u16, String)> {
    let text = std::str::from_utf8(packet).ok()?;
    let mut lines = text.split("\r\n");
    if !lines.next()?.starts_with("HTTP/1.1 200") {
        return None;
    }
    let loc = lines.find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case("location").then(|| v.trim())
    })?;
    let url = url::Url::parse(loc).ok()?;
    let host: IpAddr = url.host_str()?.parse().ok()?;
    if url.scheme() != "http" || host != from {
        return None;
    }
    Some((url.port_or_known_default()?, path_of(&url)))
}

fn path_of(url: &url::Url) -> String {
    match url.query() {
        Some(q) => format!("{}?{q}", url.path()),
        None => url.path().to_string(),
    }
}

pub(crate) struct Desc {
    name: String,
    udn: String,
    // (typ usługi, port, ścieżka sterowania)
    av: (String, u16, String),
    rc: Option<(String, u16, String)>,
    // (port, ścieżka) opisu usługi głośności z zakresem Volume
    rc_scpd: Option<(u16, String)>,
}

pub(crate) fn parse_desc(xml: &str, location: &url::Url) -> Option<Desc> {
    let base = xml_text(xml, "URLBase")
        .and_then(|b| url::Url::parse(&b).ok())
        .unwrap_or_else(|| location.clone());
    let host = location.host_str()?;
    let mut av = None;
    let mut rc = None;
    let mut rc_scpd = None;
    for svc in xml_blocks(xml, "service") {
        let (Some(kind), Some(ctl)) = (xml_text(svc, "serviceType"), xml_text(svc, "controlURL"))
        else {
            continue;
        };
        let Some(u) = base.join(&ctl).ok().filter(|u| u.scheme() == "http") else {
            continue;
        };
        // sterowanie tylko na tym samym urządzeniu, z którego przyszedł opis
        if u.host_str() != Some(host) {
            continue;
        }
        let Some(port) = u.port_or_known_default() else {
            continue;
        };
        let entry = (kind.clone(), port, path_of(&u));
        if kind.contains(":service:AVTransport:") && av.is_none() {
            av = Some(entry);
        } else if kind.contains(":service:RenderingControl:") && rc.is_none() {
            rc = Some(entry);
            rc_scpd = xml_text(svc, "SCPDURL")
                .and_then(|p| base.join(&p).ok())
                .filter(|u| u.scheme() == "http" && u.host_str() == Some(host))
                .and_then(|u| Some((u.port_or_known_default()?, path_of(&u))));
        }
    }
    Some(Desc {
        name: xml_text(xml, "friendlyName").filter(|n| !n.is_empty())?,
        udn: xml_text(xml, "UDN").unwrap_or_default(),
        av: av?,
        rc,
        rc_scpd,
    })
}

// specyfikacja RenderingControl zostawia maksimum Volume producentowi; bywa 30, 60 albo 100
fn volume_range(scpd: &str) -> Option<(f64, f64)> {
    let var = xml_blocks(scpd, "stateVariable")
        .into_iter()
        .find(|v| xml_text(v, "name").as_deref() == Some("Volume"))?;
    let num = |k: &str| xml_text(var, k)?.parse::<u32>().ok().map(f64::from);
    let (lo, hi) = (num("minimum")?, num("maximum")?);
    (hi > lo).then_some((lo, hi))
}

fn to_level(v: f64, (lo, hi): (f64, f64)) -> f64 {
    ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
}

fn from_level(level: f64, (lo, hi): (f64, f64)) -> u32 {
    (lo + level.clamp(0.0, 1.0) * (hi - lo)).round() as u32
}

fn fetch_desc(host: &str, port: u16, path: &str, wait: Duration) -> Option<Desc> {
    let mut http = Http::new(host, port, wait).ok()?;
    let r = http.send("GET", path, &[], b"").ok()?;
    if r.code != 200 {
        return None;
    }
    let xml = String::from_utf8_lossy(&r.body);
    let loc = url::Url::parse(&format!("http://{}{path}", http.host)).ok()?;
    parse_desc(&xml, &loc)
}

fn describe(ip: IpAddr, port: u16, path: &str) -> Option<Device> {
    let d = fetch_desc(&ip.to_string(), port, path, Duration::from_millis(1500))?;
    let id = if d.udn.is_empty() {
        format!("dlna:{ip}:{port}{path}")
    } else {
        format!("dlna:{}", d.udn)
    };
    Some(Device {
        id,
        name: d.name,
        host: ip.to_string(),
        port,
        kind: "dlna".into(),
        path: path.to_string(),
    })
}

pub struct Dlna {
    av: (Http, String, String),
    rc: Option<(Http, String, String)>,
    vol: (f64, f64),
    polls: u32,
}

/// Sesja DLNA: świeży opis, bo telewizor po restarcie potrafi zmienić port i ścieżki sterowania.
pub fn open(dev: &Device) -> Result<Dlna, String> {
    let d = fetch_desc(&dev.host, dev.port, &dev.path, Duration::from_secs(5))
        .ok_or_else(|| "device description unavailable".to_string())?;
    let http = |(urn, port, path): (String, u16, String)| {
        Http::new(&dev.host, port, Duration::from_secs(8)).map(|h| (h, urn, path))
    };
    let vol = d
        .rc_scpd
        .and_then(|(port, path)| {
            let r = Http::new(&dev.host, port, Duration::from_secs(5))
                .ok()?
                .send("GET", &path, &[], b"")
                .ok()?;
            (r.code == 200).then(|| volume_range(&String::from_utf8_lossy(&r.body)))?
        })
        .unwrap_or((0.0, 100.0));
    Ok(Dlna {
        av: http(d.av)?,
        rc: d.rc.map(http).transpose()?,
        vol,
        polls: 0,
    })
}

fn envelope(urn: &str, action: &str, args: &[(&str, &str)]) -> String {
    let mut inner = String::from("<InstanceID>0</InstanceID>");
    for (k, v) in args {
        inner.push_str(&format!("<{k}>{}</{k}>", esc(v)));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{}\">{inner}\
         </u:{action}></s:Body></s:Envelope>",
        esc(urn)
    )
}

fn soap(
    svc: &mut (Http, String, String),
    action: &str,
    args: &[(&str, &str)],
) -> Result<String, String> {
    let (http, urn, path) = svc;
    let body = envelope(urn, action, args);
    let soap_action = format!("\"{urn}#{action}\"");
    let r = http.send(
        "POST",
        path,
        &[
            ("Content-Type", "text/xml; charset=\"utf-8\""),
            ("SOAPAction", &soap_action),
        ],
        body.as_bytes(),
    )?;
    let text = String::from_utf8_lossy(&r.body).into_owned();
    if r.code == 200 {
        return Ok(text);
    }
    let why = xml_text(&text, "errorDescription")
        .or_else(|| xml_text(&text, "errorCode"))
        .unwrap_or_default();
    Err(format!("{action} {} {why}", r.code))
}

fn didl(m: &Media) -> String {
    let mime = if m.mime.is_empty() {
        "audio/mp4"
    } else {
        &m.mime
    };
    let art = if m.cover.is_empty() {
        String::new()
    } else {
        // część telewizorów pokazuje okładkę dopiero z profilem, a JPEG_TN zna każdy odbiornik DLNA
        format!(
            "<upnp:albumArtURI xmlns:dlna=\"urn:schemas-dlna-org:metadata-1-0/\" dlna:profileID=\"JPEG_TN\">{}</upnp:albumArtURI>",
            esc(&m.cover)
        )
    };
    format!(
        "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\"><item id=\"0\" parentID=\"-1\" restricted=\"1\">\
         <dc:title>{}</dc:title><dc:creator>{}</dc:creator><upnp:artist>{}</upnp:artist><upnp:album>{}</upnp:album>{art}\
         <upnp:class>object.item.audioItem.musicTrack</upnp:class><res protocolInfo=\"http-get:*:{}:*\">{}</res>\
         </item></DIDL-Lite>",
        esc(&m.title),
        esc(&m.artist),
        esc(&m.artist),
        esc(&m.album),
        esc(mime),
        esc(&m.url)
    )
}

fn hms(t: f64) -> String {
    let s = t.max(0.0) as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn parse_hms(s: &str) -> Option<f64> {
    let mut p = s.trim().split(':');
    let (h, m, sec) = (p.next()?, p.next()?, p.next()?);
    if p.next().is_some() {
        return None;
    }
    let h: f64 = h.parse().ok()?;
    let m: f64 = m.parse().ok()?;
    let sec: f64 = sec.parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + sec).filter(|t| t.is_finite() && *t >= 0.0)
}

impl Renderer for Dlna {
    fn load(&mut self, m: &Media, autoplay: bool) -> Result<(), String> {
        // część odbiorników odrzuca nowy adres w trakcie grania poprzedniego
        let _ = soap(&mut self.av, "Stop", &[]);
        let meta = didl(m);
        soap(
            &mut self.av,
            "SetAVTransportURI",
            &[("CurrentURI", &m.url), ("CurrentURIMetaData", &meta)],
        )
        .map_err(|e| format!("LOAD_FAILED {e}"))?;
        if autoplay {
            self.play().map_err(|e| format!("LOAD_FAILED {e}"))?;
        }
        Ok(())
    }

    fn play(&mut self) -> Result<(), String> {
        soap(&mut self.av, "Play", &[("Speed", "1")]).map(|_| ())
    }

    fn pause(&mut self) -> Result<(), String> {
        soap(&mut self.av, "Pause", &[]).map(|_| ())
    }

    fn seek(&mut self, t: f64) -> Result<(), String> {
        soap(
            &mut self.av,
            "Seek",
            &[("Unit", "REL_TIME"), ("Target", &hms(t))],
        )
        .map(|_| ())
    }

    fn volume(&mut self, level: f64) -> Result<(), String> {
        let rc = self.rc.as_mut().ok_or("no volume control")?;
        let v = from_level(level, self.vol).to_string();
        soap(
            rc,
            "SetVolume",
            &[("Channel", "Master"), ("DesiredVolume", &v)],
        )
        .map(|_| ())
    }

    fn mute(&mut self, on: bool) -> Result<(), String> {
        let rc = self.rc.as_mut().ok_or("no volume control")?;
        let v = if on { "1" } else { "0" };
        soap(rc, "SetMute", &[("Channel", "Master"), ("DesiredMute", v)]).map(|_| ())
    }

    fn poll(&mut self) -> Result<Poll, String> {
        let ti = soap(&mut self.av, "GetTransportInfo", &[])?;
        let state = match xml_text(&ti, "CurrentTransportState").as_deref() {
            Some("PLAYING") => State::Playing,
            Some("PAUSED_PLAYBACK" | "PAUSED_RECORDING") => State::Paused,
            Some("TRANSITIONING") => State::Buffering,
            _ => State::Stopped,
        };
        let pi = soap(&mut self.av, "GetPositionInfo", &[])?;
        let mut p = Poll {
            state,
            time: xml_text(&pi, "RelTime").and_then(|s| parse_hms(&s)),
            duration: xml_text(&pi, "TrackDuration").and_then(|s| parse_hms(&s)),
            volume: None,
            muted: None,
        };
        // głośność zmienia się rzadko, a każde pytanie to osobne połączenie SOAP
        self.polls += 1;
        if let Some(rc) = self.rc.as_mut().filter(|_| self.polls % 5 == 1) {
            let master = [("Channel", "Master")];
            p.volume = soap(rc, "GetVolume", &master)
                .ok()
                .and_then(|x| xml_text(&x, "CurrentVolume"))
                .and_then(|v| v.parse::<f64>().ok())
                .map(|v| to_level(v, self.vol));
            p.muted = soap(rc, "GetMute", &master)
                .ok()
                .and_then(|x| xml_text(&x, "CurrentMute"))
                .map(|m| m == "1" || m.eq_ignore_ascii_case("true"));
        }
        Ok(p)
    }

    fn stop(&mut self) {
        let _ = soap(&mut self.av, "Stop", &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESC: &str = r#"<?xml version="1.0"?>
<root xmlns="urn:schemas-upnp-org:device-1-0"><device>
<deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType>
<friendlyName>Salon TV &amp; Co</friendlyName><UDN>uuid:abc-123</UDN>
<serviceList>
<service><serviceType>urn:schemas-upnp-org:service:RenderingControl:1</serviceType>
<SCPDURL>/rc.xml</SCPDURL><controlURL>RenderingControl/ctrl</controlURL></service>
<service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType>
<controlURL>http://192.168.1.20:9197/upnp/control/AVTransport1</controlURL></service>
</serviceList></device></root>"#;

    #[test]
    fn the_description_gives_name_and_control_paths_on_the_same_host() {
        let loc = url::Url::parse("http://192.168.1.20:9197/dmr/desc.xml").unwrap();
        let d = parse_desc(DESC, &loc).unwrap();
        assert_eq!(d.name, "Salon TV & Co");
        assert_eq!(d.udn, "uuid:abc-123");
        assert_eq!(d.av.1, 9197);
        assert_eq!(d.av.2, "/upnp/control/AVTransport1");
        let rc = d.rc.unwrap();
        assert_eq!(
            (rc.0.as_str(), rc.2.as_str()),
            (
                "urn:schemas-upnp-org:service:RenderingControl:1",
                "/dmr/RenderingControl/ctrl"
            )
        );

        // sterowanie na innym komputerze w sieci nie przechodzi
        let other = DESC.replace("http://192.168.1.20:9197", "http://10.0.0.9:80");
        assert!(parse_desc(&other, &loc).is_none());
    }

    #[test]
    fn ssdp_answers_must_point_at_the_sender() {
        let pkt = b"HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nlocation: http://192.168.1.20:9197/dmr?x=1\r\nST: x\r\n\r\n";
        let ip: IpAddr = "192.168.1.20".parse().unwrap();
        assert_eq!(ssdp_location(pkt, ip), Some((9197, "/dmr?x=1".to_string())));
        assert_eq!(ssdp_location(pkt, "192.168.1.21".parse().unwrap()), None);
        let notify = b"NOTIFY * HTTP/1.1\r\nLOCATION: http://192.168.1.20/\r\n\r\n";
        assert_eq!(ssdp_location(notify, ip), None);
    }

    #[test]
    fn metadata_is_escaped_twice_inside_the_envelope() {
        let m = Media {
            url: "https://rr1.googlevideo.com/videoplayback?a=1&b=2".into(),
            mime: "audio/mp4".into(),
            title: "Rock & <Roll>".into(),
            artist: "A".into(),
            album: String::new(),
            cover: String::new(),
        };
        let meta = didl(&m);
        assert!(meta.contains("<dc:title>Rock &amp; &lt;Roll&gt;</dc:title>"));
        assert!(meta.contains("protocolInfo=\"http-get:*:audio/mp4:*\">https://rr1.googlevideo.com/videoplayback?a=1&amp;b=2</res>"));
        let env = envelope(
            "urn:x:service:AVTransport:1",
            "SetAVTransportURI",
            &[("CurrentURI", &m.url), ("CurrentURIMetaData", &meta)],
        );
        assert!(env.contains(
            "<CurrentURI>https://rr1.googlevideo.com/videoplayback?a=1&amp;b=2</CurrentURI>"
        ));
        assert!(
            env.contains("&lt;dc:title&gt;Rock &amp;amp; &amp;lt;Roll&amp;gt;&lt;/dc:title&gt;")
        );
        assert_eq!(
            xml_text(&env, "CurrentURIMetaData").as_deref(),
            Some(meta.as_str())
        );
    }

    #[test]
    fn times_use_hours_minutes_seconds() {
        assert_eq!(hms(3725.9), "1:02:05");
        assert_eq!(hms(-3.0), "0:00:00");
        assert_eq!(parse_hms("0:03:21.500"), Some(201.5));
        assert_eq!(parse_hms("00:00:07"), Some(7.0));
        assert_eq!(parse_hms("NOT_IMPLEMENTED"), None);
        assert_eq!(parse_hms("1:2:3:4"), None);
    }

    const SCPD: &str = r#"<scpd><serviceStateTable>
<stateVariable sendEvents="no"><name>Mute</name><dataType>boolean</dataType></stateVariable>
<stateVariable sendEvents="no"><name>Volume</name><dataType>ui2</dataType>
<allowedValueRange><minimum>0</minimum><maximum>50</maximum><step>1</step></allowedValueRange>
</stateVariable></serviceStateTable></scpd>"#;

    #[test]
    fn volume_follows_the_range_the_device_declares() {
        assert_eq!(volume_range(SCPD), Some((0.0, 50.0)));
        assert_eq!(volume_range("<scpd/>"), None);
        assert_eq!(from_level(0.5, (0.0, 30.0)), 15);
        assert_eq!(from_level(2.0, (0.0, 30.0)), 30);
        assert_eq!(to_level(15.0, (0.0, 30.0)), 0.5);
    }

    // sztuczny odbiornik: po Play dwa razy zgłasza granie pod koniec utworu, potem zatrzymanie
    fn fake_renderer(log: std::sync::Arc<std::sync::Mutex<Vec<String>>>) -> u16 {
        use std::io::{BufReader, Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        // (zapytania o stan po Play, czy Play już przyszło); sesja trzyma osobne połączenia AVTransport i głośności
        let state = std::sync::Arc::new(std::sync::Mutex::new((0u32, false)));
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(s) = s else { break };
                let (log, state) = (log.clone(), state.clone());
                std::thread::spawn(move || {
                    let mut r = BufReader::new(s.try_clone().unwrap());
                    let mut w = s;
                    while let Ok(first) = crate::renderer::line(&mut r) {
                        let (mut len, mut action) = (0, String::new());
                        while let Ok(h) = crate::renderer::line(&mut r) {
                            if h.is_empty() {
                                break;
                            }
                            let (k, v) = h.split_once(':').unwrap();
                            match k.to_ascii_lowercase().as_str() {
                                "content-length" => len = v.trim().parse().unwrap(),
                                "soapaction" => {
                                    action = v
                                        .trim()
                                        .trim_matches('"')
                                        .rsplit('#')
                                        .next()
                                        .unwrap()
                                        .into()
                                }
                                _ => {}
                            }
                        }
                        let mut body = vec![0; len];
                        r.read_exact(&mut body).unwrap();
                        let body = String::from_utf8(body).unwrap();
                        let reply = if first.starts_with("GET /rc.xml") {
                            SCPD.into()
                        } else if first.starts_with("GET /desc.xml") {
                            DESC.replace(
                                "http://192.168.1.20:9197/upnp/control/AVTransport1",
                                "/av",
                            )
                        } else {
                            log.lock().unwrap().push(format!("{action} {body}"));
                            match action.as_str() {
                            "Play" => {
                                state.lock().unwrap().1 = true;
                                String::new()
                            }
                            "GetTransportInfo" => {
                                let mut g = state.lock().unwrap();
                                let st = if g.1 && g.0 < 2 { "PLAYING" } else { "STOPPED" };
                                if g.1 {
                                    g.0 += 1;
                                }
                                format!("<CurrentTransportState>{st}</CurrentTransportState>")
                            }
                            "GetPositionInfo" => {
                                "<RelTime>0:03:18</RelTime><TrackDuration>0:03:20</TrackDuration>"
                                    .into()
                            }
                            "GetVolume" => "<CurrentVolume>20</CurrentVolume>".into(),
                            "GetMute" => "<CurrentMute>0</CurrentMute>".into(),
                            _ => String::new(),
                        }
                        };
                        let len = reply.len();
                        let _ =
                            write!(w, "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\n\r\n{reply}");
                    }
                });
            }
        });
        port
    }

    #[test]
    fn a_song_plays_to_the_end_on_a_fake_renderer() {
        use crate::cast::{Cmd, Status};
        use std::sync::{mpsc, Arc, Mutex};
        let log = Arc::new(Mutex::new(Vec::new()));
        let port = fake_renderer(log.clone());
        let dev = Device {
            id: "dlna:x".into(),
            name: "Fake".into(),
            host: "127.0.0.1".into(),
            port,
            kind: "dlna".into(),
            path: "/desc.xml".into(),
        };
        let seen: Arc<Mutex<Vec<Status>>> = Arc::default();
        let sink = seen.clone();
        let (tx, rx) = mpsc::channel();
        let run = std::thread::spawn(move || {
            crate::renderer::run(
                dev,
                7,
                rx,
                Arc::new(move |s: &Status| sink.lock().unwrap().push(s.clone())),
                open,
            )
        });
        let (reply, got) = tokio::sync::oneshot::channel();
        let media = serde_json::json!({
            "contentId": "https://rr1.googlevideo.com/videoplayback?a=1&b=2",
            "contentType": "audio/mp4",
            "metadata": {"title": "T", "artist": "A", "albumName": "", "images": []}
        });
        tx.send(Cmd::Load {
            media,
            start: 0.0,
            autoplay: true,
            reply,
        })
        .unwrap();
        let st = got.blocking_recv().unwrap().unwrap();
        assert_eq!((st.player.as_str(), st.volume), ("BUFFERING", 0.4));
        let end = Instant::now() + Duration::from_secs(10);
        while !seen.lock().unwrap().iter().any(|s| s.idle == "FINISHED") {
            assert!(Instant::now() < end, "no FINISHED");
            std::thread::sleep(Duration::from_millis(50));
        }
        tx.send(Cmd::Close).unwrap();
        run.join().unwrap();
        let log = log.lock().unwrap();
        let uri = log
            .iter()
            .find(|l| l.starts_with("SetAVTransportURI"))
            .unwrap();
        assert!(uri.contains(
            "<CurrentURI>https://rr1.googlevideo.com/videoplayback?a=1&amp;b=2</CurrentURI>"
        ));
        assert!(log.iter().any(|l| l.starts_with("Play ")));
        assert!(log.last().unwrap().starts_with("Stop "));
        let seen = seen.lock().unwrap();
        assert!(seen
            .iter()
            .any(|s| s.player == "PLAYING" && s.duration == 200.0));
        assert_eq!(
            seen.last().map(|s| (s.conn, s.session)),
            Some(("closed", 7))
        );
    }
}
