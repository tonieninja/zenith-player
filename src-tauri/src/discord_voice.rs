//! Dźwięk Zenitha na kanale głosowym Discorda. Mówi bot założony przez użytkownika, bo zwykłe konto nie może nadawać.
use std::io::{Read, Seek, SeekFrom};
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use songbird::driver::{Bitrate, Driver};
use songbird::input::{core::io::MediaSource, Input, RawAdapter};
use songbird::ConnectionInfo;
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::Message;

const API: &str = "https://discord.com/api/v10";
const GATEWAY: &str = "wss://gateway.discord.gg/?v=10&encoding=json";
// GUILDS i GUILD_VOICE_STATES; żaden nie wymaga włączania w portalu Discorda
const INTENTS: u32 = 1 | 1 << 7;
const EVENT: &str = "zenith-discord-voice";

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Off,
    Joining,
    On,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub guild: String,
    pub id: String,
    /// „Serwer: kanał”.
    pub name: String,
    pub bitrate: i32,
}

#[derive(Serialize, Deserialize)]
struct Login {
    token: String,
    name: String,
}

static STATE: Mutex<State> = Mutex::new(State::Off);
static STOP: Mutex<Option<watch::Sender<bool>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn state() -> State {
    lock(&STATE).clone()
}

fn set(s: State) {
    if let State::Failed(e) = &s {
        crate::diag::warn(format!("[discord voice] {e}"));
    }
    let changed = std::mem::replace(&mut *lock(&STATE), s.clone()) != s;
    if changed {
        crate::host::emit(EVENT, json!(null));
    }
}

fn file() -> Option<std::path::PathBuf> {
    Some(crate::host::local_data_dir().ok()?.join("discord-bot.bin"))
}

fn login() -> Option<Login> {
    crate::secret_store::load_json(&file()?).ok()?
}

/// Nazwa bota, którego token jest zapisany.
pub fn bot() -> Option<String> {
    login().map(|l| l.name)
}

async fn get(token: &str, path: &str) -> Result<Value, String> {
    let http = crate::player::client("DiscordBot (Zenith, 5)", 15, true).ok_or("no http client")?;
    let r = http
        .get(format!("{API}{path}"))
        .header("Authorization", format!("Bot {token}"))
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    match r.status().as_u16() {
        200 => {}
        401 => return Err("bad token".into()),
        s => return Err(format!("HTTP {s}")),
    }
    let raw = crate::rules::body(r, 8 << 20).await?;
    serde_json::from_slice(&raw).map_err(|e| e.to_string())
}

pub async fn connect(token: &str) -> Result<(), String> {
    let token = token.trim().trim_start_matches("Bot ").to_string();
    // token idzie w nagłówku, więc nowa linia ze schowka popsułaby zapytanie
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("bad token".into());
    }
    let me = get(&token, "/users/@me").await?;
    let name = me["username"].as_str().unwrap_or("bot").to_string();
    let path = file().ok_or("no folder")?;
    let text = serde_json::to_string(&Login { token, name }).map_err(|e| e.to_string())?;
    crate::secret_store::write_session(&path, &text)
}

pub fn forget() {
    stop();
    if let Some(p) = file() {
        let _ = std::fs::remove_file(p);
    }
}

fn channels(guild: &str, name: &str, list: &Value) -> Vec<Place> {
    let of = |c: &Value| {
        // 2 to kanał głosowy, 13 to scena
        matches!(c["type"].as_u64(), Some(2 | 13)).then(|| Place {
            guild: guild.to_string(),
            id: c["id"].as_str().unwrap_or("").to_string(),
            name: format!("{name}: {}", c["name"].as_str().unwrap_or("?")),
            bitrate: c["bitrate"].as_i64().unwrap_or(64_000) as i32,
        })
    };
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(of)
        .collect()
}

/// Kanały głosowe ze wszystkich serwerów, na których jest bot.
pub async fn places() -> Result<Vec<Place>, String> {
    let token = login().ok_or("no bot")?.token;
    let guilds = get(&token, "/users/@me/guilds").await?;
    let mut out = Vec::new();
    // bot do grania muzyki jest na kilku serwerach; po każdym osobne zapytanie
    for g in guilds.as_array().into_iter().flatten().take(20) {
        let id = g["id"].as_str().unwrap_or("");
        let name = g["name"].as_str().unwrap_or("?");
        let list = get(&token, &format!("/guilds/{id}/channels")).await?;
        out.extend(channels(id, name, &list));
    }
    Ok(out)
}

pub fn start(place: Place) {
    stop();
    let Some(l) = login() else {
        return set(State::Failed("no bot".into()));
    };
    let (tx, mut rx) = watch::channel(false);
    *lock(&STOP) = Some(tx);
    set(State::Joining);
    crate::rt::spawn(async move {
        let mut tries = 0;
        let end = loop {
            let done = run(&l.token, &place, rx.clone()).await;
            LISTENING.store(false, Ordering::Relaxed);
            let Err(e) = done else { break State::Off };
            if rx.has_changed().unwrap_or(true) {
                break State::Off;
            }
            // tylko zerwane nadawanie wraca samo; nieudane wejście od razu widzi ten, kto je włączył
            tries = if state() == State::On {
                1
            } else {
                tries + i32::from(tries > 0)
            };
            let Some(wait) = again_in(&e, tries) else {
                break State::Failed(e);
            };
            set(State::Joining);
            tokio::select! {
                _ = rx.changed() => break State::Off,
                () = tokio::time::sleep(wait) => {}
            }
        };
        // bez tego `is_closed` niżej widziałby jeszcze nasz odbiornik
        drop(rx);
        // nowsze nadawanie ma już własny stan
        if lock(&STOP).as_ref().is_none_or(|s| s.is_closed()) {
            set(end);
        }
    });
}

/// Discord co jakiś czas zrywa połączenie i każe wejść od nowa; 0 prób oznacza, że nadawania jeszcze nie było.
fn again_in(error: &str, tries: i32) -> Option<Duration> {
    let for_good = matches!(error, "bad token" | "left the channel" | "bad id");
    let go = !for_good && (1..=10).contains(&tries);
    go.then(|| Duration::from_secs(1 << tries.min(5)))
}

pub fn stop() {
    if let Some(s) = lock(&STOP).take() {
        let _ = s.send(true);
        set(State::Off);
    }
}

fn id<T: From<NonZeroU64>>(text: &str) -> Result<T, String> {
    let n = text.parse::<u64>().ok().and_then(NonZeroU64::new);
    n.map(T::from).ok_or_else(|| "bad id".into())
}

/// Co wiadomo o wejściu na kanał; Discord przysyła to w dwóch osobnych wiadomościach.
#[derive(Default)]
struct Joined {
    me: String,
    session: Option<String>,
    server: Option<(String, String)>,
}

impl Joined {
    fn info(&mut self, p: &Place) -> Result<Option<ConnectionInfo>, String> {
        if self.session.is_none() || self.server.is_none() {
            return Ok(None);
        }
        // sesja zostaje, bo przy zmianie serwera głosu przychodzi tylko nowy adres
        let (endpoint, token) = self.server.take().unwrap_or_default();
        Ok(Some(ConnectionInfo {
            channel_id: id(&p.id)?,
            guild_id: id(&p.guild)?,
            user_id: id(&self.me)?,
            endpoint,
            session_id: self.session.clone().unwrap_or_default(),
            token,
        }))
    }

    /// Err, gdy ktoś wyrzucił bota z kanału.
    fn take(&mut self, kind: &str, d: &Value) -> Result<(), String> {
        let text = |v: &Value| v.as_str().map(str::to_string);
        match kind {
            "READY" => self.me = text(&d["user"]["id"]).unwrap_or_default(),
            "VOICE_STATE_UPDATE" if d["user_id"] == self.me.as_str() => {
                if d["channel_id"].is_null() {
                    return Err("left the channel".into());
                }
                self.session = text(&d["session_id"]);
            }
            "VOICE_SERVER_UPDATE" => {
                self.server = text(&d["endpoint"]).zip(text(&d["token"]));
            }
            _ => {}
        }
        Ok(())
    }
}

async fn run(token: &str, p: &Place, mut stop: watch::Receiver<bool>) -> Result<(), String> {
    let err = |e: tokio_tungstenite::tungstenite::Error| e.to_string();
    let (ws, _) = tokio_tungstenite::connect_async(GATEWAY)
        .await
        .map_err(err)?;
    let (mut to, mut from) = ws.split();
    let send = |v: Value| Message::text(v.to_string());
    let place = |channel: Value| json!({ "op": 4, "d": { "guild_id": p.guild, "channel_id": channel, "self_mute": false, "self_deaf": true } });
    let mut driver = Driver::default();
    let mut joined = Joined::default();
    let mut beat = tokio::time::interval(Duration::from_secs(40));
    let mut look = tokio::time::interval(Duration::from_millis(500));
    let mut seq = Value::Null;
    let mut rate = 0;
    let limit = tokio::time::sleep(Duration::from_secs(20));
    tokio::pin!(limit);
    let mut on = false;
    let end = loop {
        tokio::select! {
            _ = stop.changed() => break Ok(()),
            () = &mut limit, if !on => break Err("no answer from Discord".to_string()),
            _ = beat.tick() => {
                if to.send(send(json!({ "op": 1, "d": seq }))).await.is_err() {
                    break Err("connection lost".into());
                }
            }
            _ = look.tick(), if on => {
                // urządzenie zmieniło częstotliwość, a wejście ma ją zapisaną na stałe
                let now = RATE.load(Ordering::Relaxed);
                if now != rate {
                    rate = now;
                    driver.play_only_input(Input::from(RawAdapter::new(Feed, rate, 2)));
                }
            }
            m = from.next() => {
                let text = match m {
                    Some(Ok(Message::Text(t))) => t,
                    Some(Ok(Message::Close(c))) => {
                        let bad = c.as_ref().is_some_and(|c| u16::from(c.code) == 4004);
                        break Err(if bad { "bad token" } else { "connection lost" }.into());
                    }
                    Some(Ok(_)) => continue,
                    Some(Err(_)) | None => break Err("connection lost".into()),
                };
                let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                if !v["s"].is_null() {
                    seq = v["s"].clone();
                }
                match v["op"].as_u64() {
                    Some(10) => {
                        let ms = v["d"]["heartbeat_interval"].as_u64().unwrap_or(40_000).max(1000);
                        beat = tokio::time::interval(Duration::from_millis(ms));
                        let who = json!({ "os": std::env::consts::OS, "browser": "Zenith", "device": "Zenith" });
                        let hello = json!({ "op": 2, "d": { "token": token, "intents": INTENTS, "properties": who } });
                        to.send(send(hello)).await.map_err(err)?;
                    }
                    Some(7 | 9) => break Err("connection lost".into()),
                    Some(0) => {
                        let kind = v["t"].as_str().unwrap_or("");
                        if let Err(e) = joined.take(kind, &v["d"]) {
                            break Err(e);
                        }
                        if kind == "READY" {
                            to.send(send(place(json!(p.id)))).await.map_err(err)?;
                        }
                        if let Some(info) = joined.info(p)? {
                            driver.connect(info).await.map_err(|e| e.to_string())?;
                            // serwer bez ulepszeń ma do 96 kb/s, a kanał sam mówi, ile przyjmie
                            driver.set_bitrate(Bitrate::Bits(p.bitrate.clamp(8000, 384_000)));
                            LISTENING.store(true, Ordering::Relaxed);
                            on = true;
                            rate = 0;
                            set(State::On);
                        }
                    }
                    _ => {}
                }
            }
        }
    };
    driver.leave();
    let _ = to.send(send(place(Value::Null))).await;
    let _ = to.close().await;
    end
}

static LISTENING: AtomicBool = AtomicBool::new(false);
static RATE: AtomicU32 = AtomicU32::new(48_000);
static RING: Mutex<Vec<f32>> = Mutex::new(Vec::new());
// głośność Zenitha jako mnożnik (bity f32): docelowa i ta, przez którą dzielimy teraz
static LEVEL: AtomicU32 = AtomicU32::new(0x3f80_0000);
static NOW: AtomicU32 = AtomicU32::new(0x3f80_0000);

/// Pół sekundy zapasu; przy dłuższym dźwięk na Discordzie zostawałby w tyle.
fn most(rate: u32) -> usize {
    rate as usize
}

pub fn level(gain: f64) {
    LEVEL.store((gain as f32).to_bits(), Ordering::Relaxed);
}

/// Mikser ścisza w ~40 ms, a ten dzielnik w ~100 ms, więc ruch suwaka nigdy nie da na kanale huku.
fn follow(now: f32, to: f32, secs: f32) -> f32 {
    if to >= now {
        return to;
    }
    to + (now - to) * (-secs / 0.1).exp()
}

/// Gotowe próbki z miksera. Woła to wątek dźwięku, więc zajęta blokada oznacza zgubiony blok, a nie czekanie.
/// `scaled`: próbki mają już głośność z suwaka, a na kanale każdy ustawia sobie własną.
pub fn hear(stereo: &[f32], rate: u32, scaled: bool) {
    if !LISTENING.load(Ordering::Relaxed) {
        return;
    }
    RATE.store(rate, Ordering::Relaxed);
    let of = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed));
    let secs = stereo.len() as f32 / 2.0 / rate.max(1) as f32;
    let now = follow(of(&NOW), of(&LEVEL), secs);
    NOW.store(now.to_bits(), Ordering::Relaxed);
    let k = if scaled { 1.0 / now.max(0.001) } else { 1.0 };
    if let Ok(mut r) = RING.try_lock() {
        // miejsce robi czytający, żeby wątek dźwięku nie sięgał po pamięć
        if r.len() + stereo.len() <= r.capacity() {
            r.extend(stereo.iter().map(|x| (x * k).clamp(-1.0, 1.0)));
        }
    }
}

struct Feed;

impl Read for Feed {
    /// Czego brakuje, zostaje ciszą: przerwa w danych zakończyłaby nadawanie.
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let want = out.len() / 8 * 2;
        if want == 0 {
            return Ok(0);
        }
        let most = most(RATE.load(Ordering::Relaxed));
        let mut r = lock(&RING);
        let need = (2 * most).saturating_sub(r.capacity());
        r.reserve(need);
        // zegar karty i zegar Discorda się rozjeżdżają, więc nadmiar trzeba czasem wyrzucić
        if r.len() > most {
            let extra = r.len() - most / 5 / 2 * 2;
            r.drain(..extra);
        }
        let got = want.min(r.len());
        for (to, v) in out.as_chunks_mut::<4>().0.iter_mut().zip(&r[..got]) {
            *to = v.to_le_bytes();
        }
        r.drain(..got);
        out[got * 4..want * 4].fill(0);
        Ok(want * 4)
    }
}

impl Seek for Feed {
    fn seek(&mut self, _: SeekFrom) -> std::io::Result<u64> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

impl MediaSource for Feed {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dropped_connection_is_tried_again_but_a_kicked_bot_stays_out() {
        let secs = |e, tries| again_in(e, tries).map(|d| d.as_secs());
        assert_eq!(secs("connection lost", 0), None);
        assert_eq!(secs("connection lost", 1), Some(2));
        assert_eq!(secs("no answer from Discord", 10), Some(32));
        assert_eq!(secs("connection lost", 11), None);
        assert_eq!(secs("left the channel", 1), None);
    }

    #[test]
    fn missing_sound_is_silence_and_a_pile_is_dropped() {
        LISTENING.store(true, Ordering::Relaxed);
        let mut out = [9u8; 80];
        assert_eq!(Feed.read(&mut out).unwrap(), 80);
        assert_eq!(out, [0; 80]);
        hear(&[0.5; 4], 48_000, false);
        assert_eq!(Feed.read(&mut out).unwrap(), 80);
        let v = |i: usize| f32::from_le_bytes(out[i * 4..][..4].try_into().unwrap());
        assert_eq!((v(3), v(4)), (0.5, 0.0));
        for _ in 0..200 {
            hear(&[0.25; 960], 48_000, false);
        }
        assert_eq!(Feed.read(&mut out).unwrap(), 80);
        assert!(lock(&RING).len() <= most(48_000) / 5);
        LISTENING.store(false, Ordering::Relaxed);
    }

    #[test]
    fn the_volume_slider_never_makes_the_channel_louder() {
        // mikser z włączonym płynnym ściszaniem ma stałą 36 ms, najwolniejszą ze wszystkich
        let (mut mixed, mut now) = (1.0f32, 1.0f32);
        for _ in 0..200 {
            now = follow(now, 0.001, 0.01);
            mixed = 0.001 + (mixed - 0.001) * (-0.01f32 / 0.036).exp();
            assert!(mixed / now <= 1.01, "{mixed} {now}");
        }
        assert!(now < 0.0011);
        assert_eq!(follow(0.1, 0.5, 0.01), 0.5);
    }

    #[test]
    fn two_messages_make_one_connection() {
        let p = Place {
            guild: "1".into(),
            id: "2".into(),
            name: String::new(),
            bitrate: 96_000,
        };
        let mut j = Joined::default();
        j.take("READY", &json!({ "user": { "id": "3" } })).unwrap();
        // cudze wejście na kanał nic nie znaczy
        let other = json!({ "user_id": "9", "channel_id": "2", "session_id": "x" });
        j.take("VOICE_STATE_UPDATE", &other).unwrap();
        let server = json!({ "endpoint": "e", "token": "t" });
        j.take("VOICE_SERVER_UPDATE", &server).unwrap();
        assert!(j.info(&p).unwrap().is_none());
        let mine = json!({ "user_id": "3", "channel_id": "2", "session_id": "s" });
        j.take("VOICE_STATE_UPDATE", &mine).unwrap();
        let info = j.info(&p).unwrap().unwrap();
        assert_eq!(
            (info.endpoint.as_str(), info.session_id.as_str()),
            ("e", "s")
        );
        assert!(j.info(&p).unwrap().is_none());
        let out = json!({ "user_id": "3", "channel_id": null });
        assert!(j.take("VOICE_STATE_UPDATE", &out).is_err());
    }

    #[test]
    fn only_voice_channels_are_offered() {
        let list = json!([{ "type": 0, "id": "1", "name": "text" }, { "type": 2, "id": "5", "name": "Music", "bitrate": 96000 }]);
        let got = channels("7", "Friends", &list);
        assert_eq!(got.len(), 1);
        assert_eq!(
            (got[0].name.as_str(), got[0].bitrate),
            ("Friends: Music", 96_000)
        );
    }
}
