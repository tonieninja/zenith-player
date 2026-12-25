//! Zenith jako ekran dla YouTube Music w telefonie: sesja YouTube Lounge i ogłaszanie się w sieci domowej (lounge_dial).
//! Telefon wysyła rozkazy przez serwery YouTube, a muzykę Zenith bierze sam, jak zawsze.

use crate::innertube::is_video_id;
use crate::native_audio::headless as engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const API: &str = "https://www.youtube.com/api/lounge/";
/// Nazwa na liście w telefonie; nazwy komputera celowo nie wysyłamy.
pub(crate) const NAME: &str = "Zenith";
const CODE_FRESH: Duration = Duration::from_secs(240);
const MAX_TRACKS: usize = 1000;
const PACK: usize = 100;
// aplikacja YouTube przełącza ekran na siebie; po odejściu telefonu wraca YouTube Music
const BACK: Duration = Duration::from_secs(600);
// serwer odzywa się co ~30 s, więc dłuższa cisza to zerwane połączenie
const SILENCE: Duration = Duration::from_secs(90);

/// Tożsamość ekranu: z nią telefon sparowany raz widzi Zenitha też po ponownym uruchomieniu.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Screen {
    pub id: String,
    pub secret: String,
    pub device: String,
}

#[derive(Default)]
struct Shared {
    screen: Option<Screen>,
    token: String,
    code: Option<(String, Instant)>,
    asking: bool,
    phones: HashMap<String, String>,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
static TASK: Mutex<Option<tokio::task::AbortHandle>> = Mutex::new(None);

fn shared<R>(f: impl FnOnce(&mut Shared) -> R) -> R {
    let mut g = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Shared::default))
}

#[derive(Default, Clone, PartialEq)]
pub struct LoungeStatus {
    /// Kod do „Połącz za pomocą kodu telewizora”, pusty przed pierwszą odpowiedzią YouTube.
    pub code: String,
    pub phones: Vec<String>,
}

pub fn lounge_start() {
    let mut task = TASK.lock().unwrap_or_else(|e| e.into_inner());
    if task.is_none() {
        *task = Some(crate::rt::spawn(run()).abort_handle());
    }
}

pub fn lounge_stop() {
    if let Some(t) = TASK.lock().unwrap_or_else(|e| e.into_inner()).take() {
        t.abort();
    }
    shared(|s| *s = Shared::default());
}

/// Stan dla ustawień; wygasły kod sam prosi o następny.
pub fn lounge_status() -> LoungeStatus {
    let (out, ask) = shared(|s| {
        let fresh = s.code.as_ref().filter(|(_, at)| at.elapsed() < CODE_FRESH);
        let ask = fresh.is_none() && !s.asking && !s.token.is_empty();
        s.asking |= ask;
        let mut phones: Vec<String> = s.phones.values().cloned().collect();
        phones.sort();
        let code = fresh.map(|(c, _)| c.clone()).unwrap_or_default();
        (LoungeStatus { code, phones }, ask)
    });
    if ask {
        crate::rt::spawn(async {
            let code = pairing_code().await;
            shared(|s| {
                s.asking = false;
                match code {
                    Ok(c) => s.code = Some((c, Instant::now())),
                    Err(e) => crate::diag::warn(format!("[lounge] code: {e}")),
                }
            });
        });
    }
    out
}

fn http() -> Result<reqwest::Client, String> {
    crate::win_proxy::wait();
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())
}

async fn text(r: reqwest::RequestBuilder) -> Result<String, String> {
    let r = r.timeout(Duration::from_secs(20)).send().await;
    let r = r.map_err(|e| e.without_url().to_string())?;
    if !r.status().is_success() {
        return Err(format!("HTTP {}", r.status().as_u16()));
    }
    r.text().await.map_err(|e| e.without_url().to_string())
}

fn secret_of(s: &Screen) -> [(&'static str, String); 2] {
    [
        ("screenIdSecret", s.secret.clone()),
        ("enforce_screen_id_secret_validation", "true".into()),
    ]
}

fn pair_form(s: &Screen) -> Vec<(&'static str, String)> {
    let mut f = vec![
        ("access_type", "permanent".into()),
        ("app", "zenith".into()),
        ("screen_id", s.id.clone()),
        ("screenId", s.id.clone()),
        ("screen_name", NAME.into()),
        ("device_id", s.device.clone()),
    ];
    f.extend(secret_of(s));
    f
}

async fn pairing_code() -> Result<String, String> {
    let (screen, token) = shared(|s| (s.screen.clone(), s.token.clone()));
    let mut form = pair_form(&screen.ok_or("no screen")?);
    form.push(("lounge_token", token));
    let url = format!("{API}pairing/get_pairing_code?ctx=pair");
    let code = text(http()?.post(url).form(&form)).await?;
    let code = code.trim();
    if code.is_empty() || code.len() > 20 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err("unexpected answer".into());
    }
    Ok(code.to_string())
}

/// Kod, który telefon podał przez sieć domową: po rejestracji YouTube łączy go z tym ekranem.
pub(crate) async fn register(code: &str) -> Result<(), String> {
    let screen = shared(|s| s.screen.clone()).ok_or("no screen")?;
    let mut form = pair_form(&screen);
    form.push(("pairing_code", code.to_string()));
    let url = format!("{API}pairing/register_pairing_code");
    text(http()?.post(url).form(&form)).await.map(drop)
}

fn screen_file() -> Result<std::path::PathBuf, String> {
    let dir = crate::host::data_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("lounge.bin"))
}

async fn new_screen() -> Result<Screen, String> {
    let url = format!("{API}pairing/generate_screen_id?enable_screen_id_secret_generation=true");
    let v: Value =
        serde_json::from_str(&text(http()?.get(url)).await?).map_err(|e| e.to_string())?;
    let part = |k: &str| v[k].as_str().filter(|s| !s.is_empty()).map(str::to_string);
    let h = crate::remote::random_hex(16).ok_or("no randomness")?;
    let s = Screen {
        id: part("screenId").ok_or("no screen id")?,
        secret: part("screenIdSecret").ok_or("no screen secret")?,
        device: format!(
            "{}-{}-4{}-a{}-{}",
            &h[..8],
            &h[8..12],
            &h[13..16],
            &h[17..20],
            &h[20..]
        ),
    };
    let json = serde_json::to_string(&s).map_err(|e| e.to_string())?;
    crate::secret_store::write_private(&screen_file()?, &json)?;
    Ok(s)
}

async fn token_for(id: &str) -> Result<String, String> {
    let url = format!("{API}pairing/get_lounge_token_batch");
    let raw = text(http()?.post(url).form(&[("screen_ids", id)])).await?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let t = v["screens"][0]["loungeToken"].as_str().ok_or("no token")?;
    Ok(t.to_string())
}

async fn run() {
    let mut dial = crate::lounge_dial::Dial::default();
    let mut theme = "m";
    let mut wait = 2;
    loop {
        let began = Instant::now();
        match session(theme, &mut dial).await {
            // telefon poprosił o drugi rodzaj aplikacji, więc od razu nowa sesja
            Ok(other) => {
                theme = other;
                continue;
            }
            Err(e) => crate::diag::warn(format!("[lounge] {e}")),
        }
        shared(|s| s.phones.clear());
        wait = if began.elapsed().as_secs() > 60 {
            2
        } else {
            (wait * 2).min(300)
        };
        tokio::time::sleep(Duration::from_secs(wait)).await;
    }
}

struct Link {
    http: reqwest::Client,
    base: Vec<(&'static str, String)>,
    sid: String,
    gs: String,
    aid: u64,
    rid: u32,
    ofs: usize,
}

impl Link {
    fn url(&self, more: &[(&'static str, String)]) -> Result<reqwest::Url, String> {
        let zx = crate::remote::random_hex(6).unwrap_or_default();
        let all = self.base.iter().chain(more).map(|(k, v)| (*k, v.as_str()));
        reqwest::Url::parse_with_params(&format!("{API}bc/bind"), all.chain([("zx", zx.as_str())]))
            .map_err(|e| e.to_string())
    }

    fn known(&self) -> Vec<(&'static str, String)> {
        vec![
            ("SID", self.sid.clone()),
            ("gsessionid", self.gs.clone()),
            ("AID", self.aid.to_string()),
        ]
    }

    async fn open(&mut self) -> Result<Vec<Msg>, String> {
        let url = self.url(&[("RID", self.rid.to_string()), ("CVER", "1".into())])?;
        self.rid += 1;
        let mut buf = text(self.http.post(url).form(&[("count", "0")]))
            .await?
            .into_bytes();
        let got = self.take(&mut buf)?;
        if self.sid.is_empty() || self.gs.is_empty() {
            return Err("no session".into());
        }
        Ok(got)
    }

    async fn listen(&self) -> Result<reqwest::Response, String> {
        let mut q = self.known();
        q.extend([
            ("RID", "rpc".into()),
            ("CI", "0".into()),
            ("TYPE", "xmlhttp".into()),
        ]);
        let r = self.http.get(self.url(&q)?).send();
        let r = tokio::time::timeout(SILENCE, r)
            .await
            .map_err(|_| "timeout")?;
        let r = r.map_err(|e| e.without_url().to_string())?;
        if r.status().is_success() {
            Ok(r)
        } else {
            Err(format!("listen HTTP {}", r.status().as_u16()))
        }
    }

    async fn send(&mut self, msgs: &[(&str, Value)]) -> Result<(), String> {
        if msgs.is_empty() {
            return Ok(());
        }
        let mut q = self.known();
        q.push(("RID", self.rid.to_string()));
        self.rid += 1;
        let form = form_of(msgs, self.ofs);
        self.ofs += msgs.len();
        text(self.http.post(self.url(&q)?).form(&form))
            .await
            .map(drop)
    }

    fn take(&mut self, buf: &mut Vec<u8>) -> Result<Vec<Msg>, String> {
        let mut out = drain(buf)?;
        for m in &out {
            self.aid = self.aid.max(m.n);
            match m.name.as_str() {
                "c" => self.sid = m.arg.as_str().unwrap_or("").into(),
                "S" => self.gs = m.arg.as_str().unwrap_or("").into(),
                _ => {}
            }
        }
        out.retain(|m| !matches!(m.name.as_str(), "c" | "S" | "noop"));
        Ok(out)
    }
}

fn form_of(msgs: &[(&str, Value)], ofs: usize) -> Vec<(String, String)> {
    let mut form = vec![
        ("count".into(), msgs.len().to_string()),
        ("ofs".into(), ofs.to_string()),
    ];
    for (i, (name, body)) in msgs.iter().enumerate() {
        form.push((format!("req{i}__sc"), name.to_string()));
        for (k, v) in body.as_object().into_iter().flatten() {
            let v = v.as_str().map_or_else(|| v.to_string(), str::to_string);
            form.push((format!("req{i}_{k}"), v));
        }
    }
    form
}

#[derive(Debug, PartialEq)]
struct Msg {
    n: u64,
    name: String,
    arg: Value,
}

/// Całe paczki z bufora: „długość\n[[nr,["nazwa",dane]],…]”; niepełna czeka na resztę.
fn drain(buf: &mut Vec<u8>) -> Result<Vec<Msg>, String> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(start) = buf[from..].iter().position(|b| !b.is_ascii_whitespace()) {
        let start = from + start;
        let Some(nl) = buf[start..].iter().position(|b| *b == b'\n') else {
            break;
        };
        // długość liczy znaki, nie bajty, więc o końcu paczki decyduje sam JSON
        let mut it =
            serde_json::Deserializer::from_slice(&buf[start + nl + 1..]).into_iter::<Value>();
        let v = match it.next() {
            Some(Ok(v)) => v,
            Some(Err(e)) if !e.is_eof() => return Err(e.to_string()),
            _ => break,
        };
        from = start + nl + 1 + it.byte_offset();
        for m in v.as_array().into_iter().flatten() {
            if let (Some(n), Some(name)) = (m[0].as_u64(), m[1][0].as_str()) {
                out.push(Msg {
                    n,
                    name: name.into(),
                    arg: m[1][1].clone(),
                });
            }
        }
    }
    buf.drain(..from);
    if buf.len() > 4 << 20 {
        return Err("message too long".into());
    }
    Ok(out)
}

async fn session(
    theme: &'static str,
    dial: &mut crate::lounge_dial::Dial,
) -> Result<&'static str, String> {
    let saved = crate::secret_store::load_json::<Screen>(&screen_file()?)?;
    let (screen, token) = match saved {
        Some(s) => match token_for(&s.id).await {
            // YouTube zapomniał ten ekran: nowy, a telefon trzeba sparować od nowa
            Err(e) if e == "no token" => {
                let s = new_screen().await?;
                let t = token_for(&s.id).await?;
                (s, t)
            }
            t => (s, t?),
        },
        None => {
            let s = new_screen().await?;
            let t = token_for(&s.id).await?;
            (s, t)
        }
    };
    shared(|s| {
        s.screen = Some(screen.clone());
        s.token = token.clone();
        s.code = None;
    });
    dial.announce(&screen.device).await;
    let mut base: Vec<(&'static str, String)> = vec![
        ("device", "LOUNGE_SCREEN".into()),
        ("id", screen.device.clone()),
        ("obfuscatedGaiaId", String::new()),
        ("name", NAME.into()),
        ("app", "zenith".into()),
        ("theme", theme.into()),
        ("capabilities", "dsp,mic,dpa,ntb,que,mus".into()),
        ("cst", "m".into()),
        ("mdxVersion", "2".into()),
        ("loungeIdToken", token),
        ("VER", "8".into()),
        ("v", "2".into()),
        ("t", "1".into()),
        (
            "deviceInfo",
            json!({ "brand": NAME, "model": NAME, "os": std::env::consts::OS }).to_string(),
        ),
    ];
    base.extend(secret_of(&screen));
    let mut link = Link {
        http: http()?,
        base,
        sid: String::new(),
        gs: String::new(),
        aid: 0,
        rid: 41_000,
        ofs: 0,
    };
    let mut told = Told::default();
    let mut alone = Instant::now();
    let first = link.open().await?;
    answer(&mut link, &mut told, first).await?;
    loop {
        let mut line = link.listen().await?;
        let mut buf = Vec::new();
        loop {
            let phones = shared(|s| !s.phones.is_empty());
            if phones {
                alone = Instant::now();
            } else if theme != "m" && alone.elapsed() > BACK {
                return Ok("m");
            }
            tokio::select! {
                piece = tokio::time::timeout(SILENCE, line.chunk()) => {
                    let piece = piece.map_err(|_| "silence")?.map_err(|e| e.without_url().to_string())?;
                    // serwer zamyka długie połączenie co parę minut; słuchamy dalej w tej samej sesji
                    let Some(piece) = piece else { break };
                    buf.extend_from_slice(&piece);
                    let got = link.take(&mut buf)?;
                    answer(&mut link, &mut told, got).await?;
                }
                other = dial.wanted() => {
                    if other != theme {
                        return Ok(other);
                    }
                }
                () = tokio::time::sleep(Duration::from_secs(1)), if phones => {
                    let news = told.news(&engine::api_state());
                    link.send(&news).await?;
                }
            }
        }
    }
}

fn phones_in(devices: &Value) -> HashMap<String, String> {
    let list: Vec<Value> = devices
        .as_str()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();
    let phones = list.iter().filter(|d| d["type"] == "REMOTE_CONTROL");
    phones
        .filter_map(|d| {
            Some((
                d["id"].as_str()?.to_string(),
                d["name"].as_str().unwrap_or("").to_string(),
            ))
        })
        .collect()
}

fn order(cmd: &str, value: f64) {
    engine::api_command(&json!({ "cmd": cmd, "value": value }));
}

async fn answer(link: &mut Link, told: &mut Told, msgs: Vec<Msg>) -> Result<(), String> {
    let mut out = Vec::new();
    for Msg { name, arg, .. } in msgs {
        let num = |k: &str| {
            arg[k]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .or(arg[k].as_f64())
        };
        match name.as_str() {
            "loungeStatus" => {
                let phones = phones_in(&arg["devices"]);
                shared(|s| s.phones = phones);
            }
            "remoteConnected" => {
                if let Some(id) = arg["id"].as_str() {
                    let phone = arg["name"].as_str().unwrap_or("").to_string();
                    shared(|s| s.phones.insert(id.into(), phone));
                }
                *told = Told {
                    list: std::mem::take(&mut told.list),
                    ..Told::default()
                };
            }
            "remoteDisconnected" => {
                shared(|s| s.phones.remove(arg["id"].as_str().unwrap_or("")));
            }
            "getNowPlaying" => out.push(("nowPlaying", told.playing(&engine::api_state()))),
            "getVolume" => out.push(("onVolumeChanged", volume(&engine::api_state()))),
            "setPlaylist" | "updatePlaylist" => {
                if let Some(id) = arg["listId"].as_str() {
                    told.list = id.into();
                }
                if let Err(e) = set_list(&arg, name == "setPlaylist").await {
                    crate::diag::warn(format!("[lounge] {name}: {e}"));
                }
            }
            "play" => order("play", 0.0),
            "pause" | "stopVideo" => order("pause", 0.0),
            "next" => order("next", 0.0),
            "previous" => order("prev", 0.0),
            "seekTo" => {
                if let Some(t) = num("newTime").filter(|t| t.is_finite()) {
                    order("seek", t.max(0.0));
                }
            }
            "setVolume" => {
                if let Some(v) = num("volume").filter(|v| (0.0..=100.0).contains(v)) {
                    order("volume", v / 100.0);
                }
            }
            _ => {}
        }
    }
    link.send(&out).await
}

/// Utwory z rozkazu telefonu i ten, od którego zacząć.
fn wanted(p: &Value) -> (Vec<String>, usize) {
    let now = p["videoId"].as_str().filter(|id| is_video_id(id));
    let ids = p["videoIds"].as_str().unwrap_or("").split(',');
    let mut ids: Vec<String> = ids
        .filter(|s| is_video_id(s))
        .take(MAX_TRACKS)
        .map(str::to_string)
        .collect();
    if ids.is_empty() {
        ids.extend(now.map(str::to_string));
    }
    let at = p["currentIndex"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .or(p["currentIndex"].as_u64().map(|n| n as usize));
    // numer wygrywa, bo ta sama piosenka może stać na liście dwa razy
    let i = at.filter(|i| ids.get(*i).is_some_and(|id| now.is_none_or(|n| n == id)));
    let i = i.or_else(|| ids.iter().position(|id| Some(id.as_str()) == now));
    (ids, i.unwrap_or(0))
}

async fn set_list(p: &Value, start: bool) -> Result<(), String> {
    let (ids, i) = wanted(p);
    if ids.is_empty() {
        if !start {
            order("pause", 0.0);
        }
        return Ok(());
    }
    let mut known: HashMap<String, Value> = engine::with_queue(|q, _| {
        q.iter()
            .filter_map(|t| Some((t["id"].as_str()?.to_string(), t.clone())))
            .collect()
    });
    let mut missing: Vec<String> = ids
        .iter()
        .filter(|id| !known.contains_key(*id))
        .cloned()
        .collect();
    missing.sort();
    missing.dedup();
    for pack in missing.chunks(PACK) {
        for t in crate::innertube::tracks_by_id_native(pack.to_vec()).await? {
            if let Some(id) = t["id"].as_str() {
                known.insert(id.to_string(), t.clone());
            }
        }
    }
    // utwór, którego YouTube Music nie opisał (np. usunięty), wypada z kolejki
    let first = ids[i].clone();
    let tracks: Vec<Value> = ids.iter().filter_map(|id| known.get(id).cloned()).collect();
    let place = |id: &str| {
        let gone = ids[..i].iter().filter(|x| !known.contains_key(*x)).count();
        let near = i - gone;
        if tracks.get(near).is_some_and(|t| t["id"] == id) {
            Some(near)
        } else {
            tracks.iter().position(|t| t["id"] == id)
        }
    };
    if tracks.is_empty() {
        return Err("no tracks".into());
    }
    if start {
        engine::play_queue(
            tracks.clone(),
            place(&first).unwrap_or(0),
            Some("YouTube Music"),
        );
        let at = p["currentTime"]
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0);
        if at >= 1.0 {
            order("seek", at);
        }
        return Ok(());
    }
    let now = engine::current_track();
    match now["id"]
        .as_str()
        .and_then(|id| tracks.iter().position(|t| t["id"] == id))
    {
        Some(i) => engine::reorder_queue(tracks, i),
        None => engine::play_queue(tracks, 0, Some("YouTube Music")),
    }
    Ok(())
}

fn volume(st: &Value) -> Value {
    let v = (st["volume"].as_f64().unwrap_or(0.0) * 100.0).round() as i64;
    json!({ "volume": v, "muted": st["muted"] == true })
}

/// Co telefon już wie; różnica z obecnym stanem to wiadomości do wysłania.
#[derive(Default)]
struct Told {
    list: String,
    id: String,
    playing: bool,
    at: f64,
    when: Option<Instant>,
    volume: Value,
    ends: Option<(bool, bool)>,
}

impl Told {
    fn playing(&self, st: &Value) -> Value {
        let id = st["track"]["id"].as_str().unwrap_or("");
        // własnych plików telefon nie zna, a obcy identyfikator pokazałby mu cudzy utwór
        if !is_video_id(id) {
            return json!({});
        }
        let d = st["duration"].as_f64().unwrap_or(0.0);
        let mut v = json!({
            "videoId": id,
            "currentTime": st["position"].as_f64().unwrap_or(0.0),
            "duration": d,
            "loadedTime": d,
            "seekableStartTime": 0,
            "seekableEndTime": d,
            "currentIndex": st["index"],
            "state": if st["playing"] == true { 1 } else { 2 },
        });
        if !self.list.is_empty() {
            v["listId"] = json!(self.list);
        }
        v
    }

    fn news(&mut self, st: &Value) -> Vec<(&'static str, Value)> {
        let mut out = Vec::new();
        let id = st["track"]["id"].as_str().unwrap_or("");
        let playing = st["playing"] == true;
        let at = st["position"].as_f64().unwrap_or(0.0);
        let gone = self.when.map_or(f64::MAX, |w| w.elapsed().as_secs_f64());
        let expected = self.at + if self.playing { gone.min(60.0) } else { 0.0 };
        let changed = self.id != id || self.playing != playing;
        if changed || (at - expected).abs() > 2.0 || (playing && gone > 5.0) {
            let body = self.playing(st);
            if changed && body["videoId"].is_string() {
                let mut state = body.clone();
                if let Some(o) = state.as_object_mut() {
                    o.retain(|k, _| !matches!(k.as_str(), "videoId" | "currentIndex" | "listId"));
                }
                out.push(("onStateChange", state));
            }
            out.push(("nowPlaying", body));
            (self.id, self.playing, self.at) = (id.into(), playing, at);
            self.when = Some(Instant::now());
        }
        let vol = volume(st);
        if vol != self.volume {
            out.push(("onVolumeChanged", vol.clone()));
            self.volume = vol;
        }
        let (i, n) = (
            st["index"].as_u64().unwrap_or(0),
            st["queueLength"].as_u64().unwrap_or(0),
        );
        let ends = Some((i > 0, i + 1 < n));
        if ends != self.ends {
            out.push((
                "onHasPreviousNextChanged",
                json!({ "hasPrevious": i > 0, "hasNext": i + 1 < n }),
            ));
            self.ends = ends;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_wait_for_the_whole_pack_and_count_characters_not_bytes() {
        let one = "[[7,[\"loungeStatus\",{\"name\":\"Zażółć 音\"}]]]\n";
        let pack = format!("{}\n{one}3\n[[8,[\"pause\"]]]\n", one.chars().count());
        let mut buf = Vec::new();
        let mut got = Vec::new();
        for b in pack.bytes() {
            buf.push(b);
            got.extend(drain(&mut buf).unwrap());
        }
        assert_eq!(got.len(), 2);
        assert_eq!(
            (got[0].n, got[0].arg["name"].as_str()),
            (7, Some("Zażółć 音"))
        );
        assert_eq!((got[1].name.as_str(), &got[1].arg), ("pause", &Value::Null));
        assert!(drain(&mut b"3\nnie json".to_vec()).is_err());
    }

    #[test]
    fn a_playlist_starts_at_its_number_even_with_repeats() {
        let list = "aaaaaaaaaaa,bbbbbbbbbbb,aaaaaaaaaaa";
        let p = json!({ "videoIds": list, "videoId": "aaaaaaaaaaa", "currentIndex": "2" });
        assert_eq!(wanted(&p).1, 2);
        let p = json!({ "videoIds": list, "videoId": "bbbbbbbbbbb", "currentIndex": "9" });
        assert_eq!(
            wanted(&p),
            (list.split(',').map(str::to_string).collect(), 1)
        );
        assert_eq!(
            wanted(&json!({ "videoId": "ccccccccccc" })),
            (vec!["ccccccccccc".into()], 0)
        );
        assert!(wanted(&json!({ "videoIds": "../x,<b>" })).0.is_empty());
    }

    #[test]
    fn the_phone_hears_only_about_changes() {
        let mut st = json!({
            "track": { "id": "aaaaaaaaaaa" }, "position": 3.0, "duration": 200.0, "playing": true,
            "muted": false, "volume": 0.4, "index": 0, "queueLength": 2,
        });
        let mut told = Told {
            list: "RQ1".into(),
            ..Told::default()
        };
        let first = told.news(&st);
        let names: Vec<_> = first.iter().map(|m| m.0).collect();
        assert_eq!(
            names,
            [
                "onStateChange",
                "nowPlaying",
                "onVolumeChanged",
                "onHasPreviousNextChanged"
            ]
        );
        assert_eq!(
            (first[1].1["listId"].as_str(), first[1].1["state"].as_i64()),
            (Some("RQ1"), Some(1))
        );
        assert_eq!(first[2].1["volume"], 40);
        assert!(told.news(&st).is_empty());
        st["position"] = json!(90.0);
        assert_eq!(told.news(&st)[0].0, "nowPlaying");
        // własny plik: telefon dostaje pusty stan, a nie cudzy utwór
        st["track"]["id"] = json!("local:1");
        assert_eq!(told.news(&st)[0], ("nowPlaying", json!({})));
    }

    #[test]
    fn sent_values_are_plain_text() {
        let f = form_of(
            &[("onVolumeChanged", json!({ "volume": 40, "muted": false }))],
            3,
        );
        let has = |k: &str, v: &str| f.iter().any(|(a, b)| a == k && b == v);
        assert!(has("count", "1") && has("ofs", "3") && has("req0__sc", "onVolumeChanged"));
        assert!(has("req0_volume", "40") && has("req0_muted", "false"));
    }
}
