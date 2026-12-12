//! Apple TV i telewizory z AirPlay: adres strumienia przez /play (AirPlay 1), odbiornik sam pobiera dźwięk.
// shortcut: bez parowania AirPlay 2 (SRP, PIN), więc urządzenie z weryfikacją odmówi; dopisać przy Apple TV do testów

use super::{Http, Media, Poll, Renderer, State};
use crate::cast::Device;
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
    let Ok(daemon) = mdns_sd::ServiceDaemon::new() else {
        return Vec::new();
    };
    let mut out: Vec<Device> = Vec::new();
    if let Ok(rx) = daemon.browse("_airplay._tcp.local.") {
        let end = Instant::now() + wait;
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(mdns_sd::ServiceEvent::ServiceResolved(s)) => {
                    let Some(ip) = s
                        .get_addresses_v4()
                        .into_iter()
                        .find(|ip| crate::renderer::device_ip(*ip))
                    else {
                        continue;
                    };
                    let f = features(s.get_property_val_str("features").unwrap_or(""));
                    if f & VIDEO == 0 {
                        continue;
                    }
                    let id = format!(
                        "airplay:{}",
                        s.get_property_val_str("deviceid").unwrap_or(&s.fullname)
                    );
                    if out.iter().any(|d| d.id == id) {
                        continue;
                    }
                    let name = s.fullname.split("._airplay").next().unwrap_or("AirPlay");
                    out.push(Device {
                        id,
                        name: name.to_string(),
                        host: ip.to_string(),
                        port: s.get_port(),
                        kind: "airplay".into(),
                        path: String::new(),
                    });
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }
    let _ = daemon.shutdown();
    out
}

pub struct AirPlay {
    http: Http,
    session: String,
}

// 401 to hasło, 403 i 470 to wymagane parowanie; okno pokazuje wtedy osobny komunikat
fn check(code: u16) -> Result<(), String> {
    match code {
        200..=299 => Ok(()),
        401 | 403 | 470 => Err("pairing required".into()),
        c => Err(format!("LOAD_FAILED http {c}")),
    }
}

fn session_id() -> String {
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
    let mut a = AirPlay {
        http: Http::new(&dev.host, dev.port, Duration::from_secs(8))?,
        session: session_id(),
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
        let mut h = vec![
            ("User-Agent", "MediaControl/1.0"),
            ("X-Apple-Session-ID", self.session.as_str()),
        ];
        h.extend_from_slice(extra);
        self.http.send(method, path, &h, body)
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
}
