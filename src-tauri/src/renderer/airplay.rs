//! AirPlay podaje odbiornikowi adres przez /play: bez kluczy w wersji 1, po sparowaniu kodem z ekranu w wersji 2.
//! Same głośniki AirPlay 2 biorą tylko dźwięk na żywo, nie adres; dopisać, gdy ktoś poprosi o HomePoda.

use super::hap::{self, Creds, Sealed};
use super::{Http, Media, Poll, Renderer, State};
use crate::cast::Device;
use plist::{Dictionary, Value};
use std::collections::HashMap;
use std::io::{BufReader, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// bit 0 w features: odbiornik przyjmuje adres do odtworzenia; same głośniki go nie mają
const VIDEO: u64 = 1;

fn features(s: &str) -> u64 {
    let hex = |p: &str| {
        let p = p.trim();
        let p = p
            .strip_prefix("0x")
            .or_else(|| p.strip_prefix("0X"))
            .unwrap_or(p);
        u64::from_str_radix(p, 16).ok()
    };
    let mut it = s.split(',');
    let lo = it.next().and_then(hex).unwrap_or(0) & 0xFFFF_FFFF;
    let hi = it.next().and_then(hex).unwrap_or(0) & 0xFFFF_FFFF;
    lo | hi << 32
}

pub fn discover(wait: Duration) -> Vec<Device> {
    let found = crate::cast::browse("_airplay._tcp.local.", wait, |s| {
        if features(s.get_property_val_str("features").unwrap_or("")) & VIDEO == 0 {
            return None;
        }
        let id = s.get_property_val_str("deviceid").unwrap_or(&s.fullname);
        let name = s.fullname.split("._airplay").next().unwrap_or("AirPlay");
        Some((format!("airplay:{id}"), name.to_string()))
    });
    let kind = |d: Device| Device {
        kind: "airplay".into(),
        ..d
    };
    found.into_iter().map(kind).collect()
}

enum Link {
    One(Http),
    Two(Box<Two>),
}

pub struct AirPlay {
    link: Link,
    session: String,
}

fn keys_path() -> Option<std::path::PathBuf> {
    crate::host::data_dir().ok().map(|d| d.join("airplay.bin"))
}

fn keys() -> HashMap<String, Creds> {
    let v = keys_path().and_then(|p| crate::secret_store::load_json(&p).ok().flatten());
    v.and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

fn keep(id: &str, c: Creds) -> Result<(), String> {
    let mut all = keys();
    all.insert(id.to_string(), c);
    let body = serde_json::to_string(&all).map_err(|e| e.to_string())?;
    crate::secret_store::write_session(&keys_path().ok_or("no app data dir")?, &body)
}

static PAIRING: Mutex<Option<(String, hap::Setup)>> = Mutex::new(None);

/// Telewizor pokazuje kod na ekranie.
pub fn pair_start(dev: &Device) -> Result<(), String> {
    let setup = hap::start(&dev.host, dev.port)?;
    *PAIRING.lock().unwrap_or_else(|p| p.into_inner()) = Some((dev.id.clone(), setup));
    Ok(())
}

/// Kod działa raz: po pomyłce telewizor pokazuje nowy, więc trzeba zacząć od `pair_start`.
pub fn pair_finish(pin: &str) -> Result<(), String> {
    let half = PAIRING.lock().unwrap_or_else(|p| p.into_inner()).take();
    let (id, setup) = half.ok_or("not pairing")?;
    keep(&id, setup.finish(pin)?)
}

struct Two {
    wire: BufReader<Sealed>,
    uri: String,
    cseq: u32,
    client: String,
    closing: Arc<AtomicBool>,
    events: Option<TcpStream>,
    beat: Instant,
}

impl Drop for Two {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::Relaxed);
        if let Some(e) = &self.events {
            let _ = e.shutdown(std::net::Shutdown::Both);
        }
    }
}

fn dict(items: Vec<(&str, Value)>) -> Vec<u8> {
    let d: Dictionary = items.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    let mut out = Vec::new();
    // zapis do pamięci zwykłych liczb i napisów nie ma jak zawieść
    let _ = Value::Dictionary(d).to_writer_binary(&mut out);
    out
}

fn ntp() -> [u8; 8] {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = (t.as_secs() + 2_208_988_800) as u32;
    let part = ((t.subsec_nanos() as u64) << 32) / 1_000_000_000;
    let mut b = [0; 8];
    b[..4].copy_from_slice(&secs.to_be_bytes());
    b[4..].copy_from_slice(&(part as u32).to_be_bytes());
    b
}

/// Odpowiedź na pytanie telewizora o czas: jego chwila wysłania i dwa razy nasza.
fn clock_reply(ask: &[u8]) -> Option<[u8; 32]> {
    let sent = ask.get(24..32)?;
    let mut b = [0; 32];
    b[..4].copy_from_slice(&[ask[0], 0xD3, 0, 7]);
    b[8..16].copy_from_slice(sent);
    let now = ntp();
    b[16..24].copy_from_slice(&now);
    b[24..32].copy_from_slice(&now);
    Some(b)
}

fn clock(local: IpAddr, closing: Arc<AtomicBool>) -> Result<u16, String> {
    let s = UdpSocket::bind((local, 0)).map_err(|e| e.to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
    let port = s.local_addr().map_err(|e| e.to_string())?.port();
    std::thread::spawn(move || {
        let mut b = [0; 128];
        while !closing.load(Ordering::Relaxed) {
            if let Ok((n, from)) = s.recv_from(&mut b) {
                if let Some(r) = clock_reply(&b[..n]) {
                    let _ = s.send_to(&r, from);
                }
            }
        }
    });
    Ok(port)
}

/// Telewizor zgłasza tu swoje zdarzenia i czeka na potwierdzenie każdego; bez tego kanału nie zacznie grać.
fn events(mut c: BufReader<Sealed>) {
    while let Ok(first) = super::line(&mut c) {
        let proto = first.rsplit(' ').next().unwrap_or("RTSP/1.0").to_string();
        let (mut len, mut seq) = (0, String::new());
        while let Ok(l) = super::line(&mut c) {
            let Some((k, v)) = l.split_once(':') else {
                break;
            };
            match k.trim().to_ascii_lowercase().as_str() {
                "content-length" => len = v.trim().parse().unwrap_or(0),
                "cseq" => seq = format!("CSeq: {}\r\n", v.trim()),
                _ => {}
            }
        }
        if len > super::MAX_BODY || std::io::Read::read_exact(&mut c, &mut vec![0; len]).is_err() {
            return;
        }
        let r = format!("{proto} 200 OK\r\nContent-Length: 0\r\nAudio-Latency: 0\r\n{seq}\r\n");
        if c.get_mut().write_all(r.as_bytes()).is_err() {
            return;
        }
    }
}

impl Two {
    fn open(dev: &Device, creds: &Creds, session: &str) -> Result<Two, String> {
        let mut http = Http::new(&dev.host, dev.port, Duration::from_secs(8))?;
        let shared = hap::verify(&mut http, creds)?;
        let tcp = http.into_tcp()?;
        let local = tcp.local_addr().map_err(|e| e.to_string())?.ip();
        let peer = tcp.peer_addr().map_err(|e| e.to_string())?.ip();
        let wire = Sealed::new(
            tcp,
            &shared,
            "Control-Salt",
            "Control-Write-Encryption-Key",
            "Control-Read-Encryption-Key",
        );
        let id = u32::from_str_radix(&session[..8], 16).unwrap_or(1);
        let mut two = Two {
            wire: BufReader::new(wire),
            uri: format!("rtsp://{local}/{id}"),
            cseq: 0,
            client: session.replace('-', "")[16..].to_string(),
            closing: Arc::default(),
            events: None,
            beat: Instant::now(),
        };
        let port = clock(local, two.closing.clone())?;
        // adres sprzętowy jest zmyślony: prawdziwego odbiornik nie potrzebuje, a to dana o komputerze
        let mac: Vec<&str> = (0..6).map(|i| &two.client[i * 2..i * 2 + 2]).collect();
        let mac = mac.join(":");
        let body = dict(vec![
            ("deviceID", mac.as_str().into()),
            ("macAddress", mac.as_str().into()),
            ("sessionUUID", session.into()),
            ("timingPort", Value::Integer(port.into())),
            ("timingProtocol", "NTP".into()),
            ("isMultiSelectAirPlay", true.into()),
            ("groupContainsGroupLeader", false.into()),
            ("model", "iPhone14,3".into()),
            ("name", "Zenith".into()),
            ("osName", "iPhone OS".into()),
            ("osVersion", "16.5".into()),
            ("osBuildVersion", "20F66".into()),
            ("sourceVersion", "690.7.1".into()),
            ("senderSupportsRelay", false.into()),
            ("statsCollectionEnabled", false.into()),
        ]);
        let r = two.rtsp("SETUP", "", &body)?;
        let r = Value::from_reader(std::io::Cursor::new(r.body)).map_err(|e| e.to_string())?;
        let at = r
            .as_dictionary()
            .and_then(|d| d.get("eventPort")?.as_unsigned_integer());
        if let Some(at) = at.and_then(|p| u16::try_from(p).ok()).filter(|p| *p > 0) {
            let s = TcpStream::connect_timeout(&SocketAddr::new(peer, at), Duration::from_secs(4))
                .map_err(|e| e.to_string())?;
            two.events = s.try_clone().ok();
            // nazwy na odwrót, bo w tym kanale to telewizor pyta
            let s = Sealed::new(
                s,
                &shared,
                "Events-Salt",
                "Events-Read-Encryption-Key",
                "Events-Write-Encryption-Key",
            );
            std::thread::spawn(move || events(BufReader::new(s)));
        }
        two.rtsp("RECORD", "", b"")?;
        Ok(two)
    }

    fn rtsp(&mut self, method: &str, path: &str, body: &[u8]) -> Result<super::Reply, String> {
        let uri = if path.is_empty() {
            self.uri.clone()
        } else {
            path.to_string()
        };
        let r = self.ask(method, &uri, "RTSP/1.0", &[], body)?;
        check(r.code)?;
        Ok(r)
    }

    fn ask(
        &mut self,
        method: &str,
        uri: &str,
        proto: &str,
        extra: &[(&str, &str)],
        body: &[u8],
    ) -> Result<super::Reply, String> {
        let mut head = format!(
            "{method} {uri} {proto}\r\nCSeq: {}\r\nUser-Agent: AirPlay/550.10\r\nDACP-ID: {id}\r\n\
             Client-Instance: {id}\r\nX-Apple-ProtocolVersion: 1\r\nX-Apple-Stream-ID: 1\r\nContent-Length: {}\r\n",
            self.cseq,
            body.len(),
            id = self.client,
        );
        self.cseq += 1;
        if !body.is_empty() {
            head.push_str("Content-Type: application/x-apple-binary-plist\r\n");
        }
        for (k, v) in extra {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str("\r\n");
        let w = self.wire.get_mut();
        w.write_all(head.as_bytes())
            .and_then(|_| w.write_all(body))
            .map_err(|e| e.to_string())?;
        Ok(super::read_reply(&mut self.wire, true)?.0)
    }
}

// 401 to hasło, 403 i 470 to wymagane parowanie; okno pokazuje wtedy osobny komunikat
fn check(code: u16) -> Result<(), String> {
    match code {
        200..=299 => Ok(()),
        401 | 403 | 470 => Err("pairing required".into()),
        c => Err(format!("LOAD_FAILED http {c}")),
    }
}

pub(super) fn session_id() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::getrandom(&mut b);
    let h: String = b.iter().map(|x| format!("{x:02X}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

pub fn open(dev: &Device) -> Result<AirPlay, String> {
    let session = session_id();
    if let Some(c) = keys().get(&dev.id) {
        let two = Two::open(dev, c, &session)?;
        return Ok(AirPlay {
            link: Link::Two(Box::new(two)),
            session,
        });
    }
    let mut a = AirPlay {
        link: Link::One(Http::new(&dev.host, dev.port, Duration::from_secs(8))?),
        session,
    };
    let r = a.send("GET", "/server-info", &[], b"")?;
    check(r.code).map_err(|e| e.replace("LOAD_FAILED ", ""))?;
    Ok(a)
}

impl AirPlay {
    fn send(
        &mut self,
        method: &str,
        path: &str,
        extra: &[(&str, &str)],
        body: &[u8],
    ) -> Result<super::Reply, String> {
        let id = ("X-Apple-Session-ID", self.session.as_str());
        match &mut self.link {
            Link::One(http) => {
                let mut h = vec![("User-Agent", "MediaControl/1.0"), id];
                h.extend_from_slice(extra);
                http.send(method, path, &h, body)
            }
            Link::Two(two) => two.ask(method, path, "HTTP/1.1", &[id], body),
        }
    }

    fn post(&mut self, path: &str) -> Result<(), String> {
        let r = self.send("POST", path, &[], b"")?;
        check(r.code)
    }
}

fn playback(body: &[u8]) -> Poll {
    let mut p = Poll {
        state: State::Stopped,
        time: None,
        duration: None,
        volume: None,
        muted: None,
    };
    let Ok(v) = plist::Value::from_reader(std::io::Cursor::new(body)) else {
        return p;
    };
    let Some(d) = v.as_dictionary() else {
        return p;
    };
    let num = |k: &str| {
        let v = d.get(k)?;
        v.as_real()
            .or_else(|| v.as_signed_integer().map(|i| i as f64))
            .filter(|x| x.is_finite())
    };
    // UxPlay zapisuje flagi jako liczby 0/1, a Apple TV jako wartości logiczne
    let flag = |k: &str| {
        d.get(k)
            .and_then(|v| {
                v.as_boolean()
                    .or_else(|| v.as_unsigned_integer().map(|i| i != 0))
                    .or_else(|| v.as_signed_integer().map(|i| i != 0))
            })
            .unwrap_or(false)
    };
    p.time = num("position");
    p.duration = num("duration");
    let rate = num("rate").unwrap_or(0.0);
    // po końcu utworu i po zamknięciu go pilotem odbiornik nie zna już długości
    p.state = if p.duration.is_none() && !flag("readyToPlay") {
        State::Stopped
    } else if rate > 0.0 && flag("playbackBufferEmpty") {
        State::Buffering
    } else if rate > 0.0 {
        State::Playing
    } else if flag("readyToPlay") {
        State::Paused
    } else {
        State::Buffering
    };
    p
}

impl Renderer for AirPlay {
    fn load(&mut self, m: &Media, autoplay: bool) -> Result<(), String> {
        if let Link::Two(_) = self.link {
            let body = dict(vec![
                ("Content-Location", m.url.as_str().into()),
                ("Start-Position-Seconds", 0.0.into()),
                ("uuid", session_id().into()),
                ("streamType", Value::Integer(1.into())),
                ("mediaType", "file".into()),
                ("volume", 1.0.into()),
                ("model", "iPhone14,3".into()),
                ("clientBundleID", "Zenith".into()),
                ("clientProcName", "Zenith".into()),
                ("osBuildVersion", "20F66".into()),
                ("rate", 1.0.into()),
            ]);
            let r = self.send("POST", "/play", &[], &body)?;
            check(r.code)?;
            // AirPlay 2 wczytuje zatrzymane, dopóki nie dostanie prędkości
            return if autoplay { self.play() } else { self.pause() };
        }
        let body = format!("Content-Location: {}\nStart-Position: 0\n", m.url);
        let r = self.send(
            "POST",
            "/play",
            &[("Content-Type", "text/parameters")],
            body.as_bytes(),
        )?;
        check(r.code)?;
        if !autoplay {
            self.pause()?;
        }
        Ok(())
    }

    fn play(&mut self) -> Result<(), String> {
        self.post("/rate?value=1.000000")
    }

    fn pause(&mut self) -> Result<(), String> {
        self.post("/rate?value=0.000000")
    }

    fn seek(&mut self, t: f64) -> Result<(), String> {
        self.post(&format!("/scrub?position={:.3}", t.max(0.0)))
    }

    // AirPlay z obrazem nie ma głośności; zmienia się ją pilotem odbiornika
    fn volume(&mut self, _level: f64) -> Result<(), String> {
        Err("unsupported".into())
    }

    fn mute(&mut self, _on: bool) -> Result<(), String> {
        Err("unsupported".into())
    }

    fn poll(&mut self) -> Result<Poll, String> {
        if let Link::Two(two) = &mut self.link {
            // bez tego sygnału co 2 s telewizor uznaje nadawcę za zgubionego
            if two.beat.elapsed() > Duration::from_millis(1500) {
                two.beat = Instant::now();
                two.rtsp("POST", "/feedback", b"")?;
            }
        }
        let r = self.send("GET", "/playback-info", &[], b"")?;
        check(r.code).map_err(|e| e.replace("LOAD_FAILED ", ""))?;
        Ok(playback(&r.body))
    }

    fn stop(&mut self) {
        let _ = self.post("/stop");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_sent_as_numbers_count_like_booleans() {
        let body = |ready: &str| {
            format!(
                r#"<?xml version="1.0"?><plist version="1.0"><dict>
<key>duration</key><real>200</real><key>position</key><real>60</real>
<key>rate</key><real>0</real><key>readyToPlay</key>{ready}</dict></plist>"#
            )
        };
        assert_eq!(
            playback(body("<integer>1</integer>").as_bytes()).state,
            State::Paused
        );
        assert_eq!(playback(body("<true/>").as_bytes()).state, State::Paused);
        assert_eq!(
            playback(body("<integer>0</integer>").as_bytes()).state,
            State::Buffering
        );
        assert_eq!(playback(b"").state, State::Stopped);
    }

    #[test]
    fn features_combine_both_words_and_keep_the_video_bit() {
        assert_eq!(features("0x5A7FFFF7,0x1E"), 0x1E_5A7F_FFF7);
        assert_eq!(features("0x77"), 0x77);
        assert_eq!(features("junk") & VIDEO, 0);
        assert_eq!(features("0x4A7FCA00,0xBC354BD0") & VIDEO, 0);
    }

    #[test]
    fn playback_info_maps_to_player_states() {
        let info = |body: &str| {
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
                 \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\"><plist version=\"1.0\"><dict>{body}</dict></plist>"
            )
        };
        let playing = info(
            "<key>duration</key><real>200.5</real><key>loadedTimeRanges</key><array><dict><key>duration</key>\
             <real>9</real><key>start</key><real>0</real></dict></array><key>playbackBufferEmpty</key><false/>\
             <key>position</key><real>12.25</real><key>rate</key><real>1</real><key>readyToPlay</key><true/>",
        );
        let p = playback(playing.as_bytes());
        assert_eq!(
            (p.state, p.time, p.duration),
            (State::Playing, Some(12.25), Some(200.5))
        );

        let paused = info("<key>duration</key><real>200</real><key>position</key><integer>30</integer><key>rate</key><real>0</real><key>readyToPlay</key><true/>");
        let p = playback(paused.as_bytes());
        assert_eq!((p.state, p.time), (State::Paused, Some(30.0)));

        let ended = info("<key>readyToPlay</key><false/>");
        assert_eq!(playback(ended.as_bytes()).state, State::Stopped);
        assert_eq!(playback(b"").state, State::Stopped);
    }

    #[test]
    fn refusals_tell_pairing_from_other_errors() {
        assert!(check(204).is_ok());
        assert_eq!(check(403).unwrap_err(), "pairing required");
        assert_eq!(check(470).unwrap_err(), "pairing required");
        assert_eq!(check(500).unwrap_err(), "LOAD_FAILED http 500");
    }

    #[test]
    fn the_clock_answers_with_the_question_time_and_ours() {
        let mut ask = [0u8; 32];
        (ask[0], ask[1]) = (0x80, 0xD2);
        ask[24..32].copy_from_slice(b"whenSent");
        let r = clock_reply(&ask).unwrap();
        assert_eq!((r[0], r[1], &r[8..16]), (0x80, 0xD3, &b"whenSent"[..]));
        assert_eq!(r[16..24], r[24..32]);
        assert!(clock_reply(&ask[..20]).is_none());
    }

    // odbiornik podany w ZENITH_AIRPLAY=ip:port:kod
    #[test]
    #[ignore]
    fn a_receiver_pairs_and_plays() {
        let at = std::env::var("ZENITH_AIRPLAY").unwrap();
        let at: Vec<&str> = at.split(':').collect();
        let dev = Device {
            id: "airplay:test".into(),
            name: "test".into(),
            host: at[0].into(),
            port: at[1].parse().unwrap(),
            kind: "airplay".into(),
            path: String::new(),
        };
        let wrong = hap::start(&dev.host, dev.port).unwrap().finish("0000");
        assert_eq!(wrong.err().unwrap(), "bad pin");
        let creds = hap::start(&dev.host, dev.port)
            .unwrap()
            .finish(at[2])
            .unwrap();
        let session = session_id();
        let two = Two::open(&dev, &creds, &session).unwrap();
        let mut a = AirPlay {
            link: Link::Two(Box::new(two)),
            session,
        };
        let m = Media {
            url: format!("http://192.0.2.1/{}", "x".repeat(3000)),
            mime: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            cover: String::new(),
        };
        a.load(&m, true).unwrap();
        a.seek(30.0).unwrap();
        std::thread::sleep(Duration::from_secs(2));
        let p = a.poll().unwrap();
        assert_eq!((p.state, p.time), (State::Playing, Some(30.0)));
        a.pause().unwrap();
        assert_eq!(a.poll().unwrap().state, State::Paused);
        a.stop();
    }
}
