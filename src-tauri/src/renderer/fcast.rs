//! Odbiorniki FCast (Grayjay i jego programy na telewizor): zwykłe TCP, ramka z długością, numerem rozkazu i JSON-em.
// protokół w wersji 2, bo zna ją każdy odbiornik; wersja 3 dochodzi, gdy będzie potrzebny tytuł na ekranie

use super::{Media, Poll, Renderer, State};
use crate::cast::Device;
use serde_json::{json, Value};
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::time::Duration;

const PLAY: u8 = 1;
const PAUSE: u8 = 2;
const RESUME: u8 = 3;
const STOP: u8 = 4;
const SEEK: u8 = 5;
const PLAYBACK_UPDATE: u8 = 6;
const VOLUME_UPDATE: u8 = 7;
const SET_VOLUME: u8 = 8;
const PLAYBACK_ERROR: u8 = 9;
const VERSION: u8 = 11;
const PING: u8 = 12;
const PONG: u8 = 13;
const MAX_BODY: usize = 1 << 20;

pub fn discover(wait: Duration) -> Vec<Device> {
    let found = crate::cast::browse("_fcast._tcp.local.", wait, |s| {
        let name = s.fullname.split("._fcast").next().unwrap_or("FCast");
        Some((format!("fcast:{}", s.fullname), name.to_string()))
    });
    let kind = |d: Device| Device {
        kind: "fcast".into(),
        ..d
    };
    found.into_iter().map(kind).collect()
}

pub struct FCast {
    sock: TcpStream,
    buf: Vec<u8>,
    now: Poll,
    failed: Option<String>,
    // głośność sprzed wyciszenia: protokół nie zna wyciszenia
    level: f64,
}

pub fn open(dev: &Device) -> Result<FCast, String> {
    let ip: IpAddr = dev.host.parse().map_err(|_| "bad host".to_string())?;
    let err = |e: std::io::Error| e.to_string();
    let wait = Duration::from_secs(5);
    let sock = TcpStream::connect_timeout(&SocketAddr::new(ip, dev.port), wait).map_err(err)?;
    let _ = sock.set_nodelay(true);
    sock.set_write_timeout(Some(wait)).map_err(err)?;
    // stan przychodzi sam, więc odczyt tylko zabiera to, co już dotarło
    sock.set_read_timeout(Some(Duration::from_millis(30)))
        .map_err(err)?;
    let mut f = FCast {
        sock,
        buf: Vec::new(),
        now: Poll {
            state: State::Stopped,
            time: None,
            duration: None,
            volume: None,
            muted: None,
        },
        failed: None,
        level: 1.0,
    };
    f.send(VERSION, Some(json!({ "version": 2 })))?;
    Ok(f)
}

fn frame(op: u8, body: Option<&Value>) -> Vec<u8> {
    let body = body.map(Value::to_string).unwrap_or_default();
    let mut out = (body.len() as u32 + 1).to_le_bytes().to_vec();
    out.push(op);
    out.extend_from_slice(body.as_bytes());
    out
}

fn take_frames(buf: &mut Vec<u8>) -> Result<Vec<(u8, Value)>, String> {
    let mut out = Vec::new();
    while buf.len() >= 5 {
        let len = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
        if len == 0 || len > MAX_BODY {
            return Err("corrupt frame".into());
        }
        if buf.len() < 4 + len {
            break;
        }
        let body = serde_json::from_slice(&buf[5..4 + len]).unwrap_or(Value::Null);
        out.push((buf[4], body));
        buf.drain(..4 + len);
    }
    Ok(out)
}

impl FCast {
    fn send(&mut self, op: u8, body: Option<Value>) -> Result<(), String> {
        self.sock
            .write_all(&frame(op, body.as_ref()))
            .map_err(|e| e.to_string())
    }

    fn receive(&mut self) -> Result<(), String> {
        let mut chunk = [0u8; 8192];
        loop {
            match self.sock.read(&mut chunk) {
                Ok(0) => return Err("closed by device".into()),
                // odbiornik, który nadaje bez przerwy, zapełniłby pamięć przed pierwszą ramką
                Ok(_) if self.buf.len() > 4 * MAX_BODY => return Err("too much data".into()),
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => break,
                Err(e) => return Err(e.to_string()),
            }
        }
        for (op, body) in take_frames(&mut self.buf)? {
            match op {
                PING => self.send(PONG, None)?,
                PLAYBACK_ERROR => {
                    let why = body["message"].as_str().unwrap_or("playback error");
                    self.failed = Some(why.chars().take(200).collect());
                }
                _ => note(&mut self.now, op, &body),
            }
        }
        if let Some(v) = self.now.volume.filter(|v| *v > 0.0) {
            self.level = v;
        }
        Ok(())
    }
}

fn note(now: &mut Poll, op: u8, body: &Value) {
    match op {
        PLAYBACK_UPDATE => {
            now.state = match body["state"].as_u64() {
                Some(1) => State::Playing,
                Some(2) => State::Paused,
                _ => State::Stopped,
            };
            now.time = body["time"].as_f64();
            now.duration = body["duration"].as_f64();
        }
        VOLUME_UPDATE => {
            now.volume = body["volume"].as_f64().map(|v| v.clamp(0.0, 1.0));
            now.muted = now.volume.map(|v| v == 0.0);
        }
        _ => {}
    }
}

impl Renderer for FCast {
    fn load(&mut self, m: &Media, autoplay: bool) -> Result<(), String> {
        self.failed = None;
        self.now.state = State::Stopped;
        let container = m.mime.split(';').next().unwrap_or("audio/mp4");
        self.send(PLAY, Some(json!({ "container": container, "url": m.url })))?;
        if autoplay {
            return Ok(());
        }
        self.pause()
    }

    fn play(&mut self) -> Result<(), String> {
        self.send(RESUME, None)
    }

    fn pause(&mut self) -> Result<(), String> {
        self.send(PAUSE, None)
    }

    fn seek(&mut self, t: f64) -> Result<(), String> {
        self.send(SEEK, Some(json!({ "time": t })))
    }

    fn volume(&mut self, level: f64) -> Result<(), String> {
        self.level = level;
        self.send(SET_VOLUME, Some(json!({ "volume": level })))
    }

    fn mute(&mut self, on: bool) -> Result<(), String> {
        let level = if on { 0.0 } else { self.level };
        self.send(SET_VOLUME, Some(json!({ "volume": level })))
    }

    fn poll(&mut self) -> Result<Poll, String> {
        self.receive()?;
        if let Some(why) = self.failed.take() {
            crate::diag::warn(format!("[Zenith] fcast receiver: {why}"));
            self.now.state = State::Stopped;
        }
        Ok(Poll { ..self.now })
    }

    fn stop(&mut self) {
        let _ = self.send(STOP, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_survive_being_cut_and_glued() {
        let two = [
            frame(SEEK, Some(&json!({ "time": 12.5 }))),
            frame(PING, None),
        ]
        .concat();
        let mut buf = two[..9].to_vec();
        assert!(take_frames(&mut buf).unwrap().is_empty());
        buf.extend_from_slice(&two[9..]);
        let got = take_frames(&mut buf).unwrap();
        assert_eq!(got, [(SEEK, json!({ "time": 12.5 })), (PING, Value::Null)]);
        assert!(buf.is_empty());
        assert!(take_frames(&mut vec![0xff; 8]).is_err());
    }

    #[test]
    fn broken_frames_never_panic() {
        let two = [frame(PING, None), frame(SEEK, Some(&json!({ "time": 1 })))];
        crate::mangled::bytes(&[two.concat()], |b| drop(take_frames(&mut b.to_vec())));
    }

    #[test]
    fn a_receiver_that_never_stops_talking_is_dropped() {
        let tv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let dev = Device {
            id: "fcast:tv".into(),
            name: "TV".into(),
            host: "127.0.0.1".into(),
            port: tv.local_addr().unwrap().port(),
            kind: "fcast".into(),
            path: String::new(),
        };
        let talker = std::thread::spawn(move || {
            let (mut s, _) = tv.accept().unwrap();
            while s.write_all(&[1; 65536]).is_ok() {}
        });
        let mut f = open(&dev).unwrap();
        assert!(f.receive().is_err());
        assert!(f.buf.len() < 5 * MAX_BODY);
        drop(f);
        talker.join().unwrap();
    }

    #[test]
    fn plays_on_a_fake_receiver() {
        let tv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let dev = Device {
            id: "fcast:tv".into(),
            name: "TV".into(),
            host: "127.0.0.1".into(),
            port: tv.local_addr().unwrap().port(),
            kind: "fcast".into(),
            path: String::new(),
        };
        let receiver = std::thread::spawn(move || {
            let (mut s, _) = tv.accept().unwrap();
            let mut buf = Vec::new();
            let mut got = Vec::new();
            while got.len() < 3 {
                let mut chunk = [0u8; 512];
                let n = s.read(&mut chunk).unwrap();
                buf.extend_from_slice(&chunk[..n]);
                got.extend(take_frames(&mut buf).unwrap());
            }
            let state = json!({ "generationTime": 1, "time": 3.5, "duration": 200.0, "state": 1, "speed": 1.0 });
            s.write_all(&frame(PLAYBACK_UPDATE, Some(&state))).unwrap();
            s.write_all(&frame(VOLUME_UPDATE, Some(&json!({ "volume": 0.4 }))))
                .unwrap();
            // połączenie ma żyć, dopóki test nie odczyta stanu
            let _ = s.read(&mut [0u8; 64]);
            got
        });
        let mut f = open(&dev).unwrap();
        let song = Media {
            url: "https://example.com/a".into(),
            mime: "audio/webm; codecs=\"opus\"".into(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            cover: String::new(),
        };
        f.load(&song, true).unwrap();
        f.seek(3.5).unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(5);
        let mut p = f.poll().unwrap();
        while p.volume.is_none() && std::time::Instant::now() < end {
            p = f.poll().unwrap();
        }
        assert_eq!(
            (p.state, p.time, p.volume),
            (State::Playing, Some(3.5), Some(0.4))
        );
        f.stop();
        let got = receiver.join().unwrap();
        assert_eq!(got[0], (VERSION, json!({ "version": 2 })));
        assert_eq!(got[1].1["container"], "audio/webm");
        assert_eq!(got[2], (SEEK, json!({ "time": 3.5 })));
    }
}
