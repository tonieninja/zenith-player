//! Odsłuchy z innych programów (Spotify, przeglądarka) na konta Last.fm i ListenBrainz połączone w Zenith.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::scrobble_clean::Listen;

/// Programy wybrane w ustawieniach jako `{"id": "nazwa"}`; brak wpisów to wyłączona funkcja.
pub const KEY: &str = "zenith_scrobble_apps";
const EVERY: Duration = Duration::from_secs(5);
/// Dłuższa przerwa między odczytami to uśpiony komputer, a nie słuchanie.
const MAX_GAP: f64 = 10.0;
/// Kilka dni słuchania bez sieci; starszych Last.fm i tak nie przyjmuje.
pub const KEEP_FAILED: usize = 500;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Player {
    pub app: String,
    pub name: String,
    pub title: String,
    pub artist: String,
    album: String,
    /// Długość w sekundach; 0, gdy program jej nie podaje.
    length: f64,
    at: f64,
    playing: bool,
}

/// Odsłuch w jednym programie między kolejnymi odczytami.
#[derive(Default)]
struct Heard {
    song: (String, String),
    at: f64,
    secs: f64,
    began: u64,
    playing: bool,
    told: bool,
    done: bool,
}

#[derive(Debug, PartialEq)]
enum Act {
    NowPlaying,
    Scrobble { began: u64 },
}

impl Heard {
    fn step(&mut self, p: &Player, passed: f64, now: u64) -> Option<Act> {
        // serwisy nie przyjmują utworów do 30 s, a tyle trwa też większość reklam
        if p.artist.is_empty() || p.title.is_empty() || (p.length > 0.0 && p.length <= 30.0) {
            *self = Self::default();
            return None;
        }
        // ten sam utwór od nowa: pozycja wróciła na początek, gdy odsłuch był już policzony
        let again = self.done && p.at < 15.0 && p.at + 5.0 < self.at;
        if again || self.song.0 != p.title || self.song.1 != p.artist {
            *self = Self {
                song: (p.title.clone(), p.artist.clone()),
                began: now,
                ..Self::default()
            };
        } else if self.playing && p.playing {
            self.secs += passed;
        }
        self.at = p.at;
        self.playing = p.playing;
        let enough = match p.length > 0.0 {
            true => crate::native_audio::scrobble_threshold(p.length),
            false => 240.0,
        };
        if !self.done && self.secs >= enough {
            self.done = true;
            return Some(Act::Scrobble { began: self.began });
        }
        if p.playing && !self.told {
            self.told = true;
            return Some(Act::NowPlaying);
        }
        None
    }
}

fn chosen() -> HashMap<String, String> {
    crate::prefs::value(KEY)
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

/// Co teraz gra w innych programach, do listy w ustawieniach.
pub fn other_players() -> Vec<Player> {
    imp::players().unwrap_or_default()
}

/// Pilnuje wybranych programów; wołane przy starcie i po zmianie wyboru, bez wyboru kończy pracę.
pub fn watch() {
    static ON: AtomicBool = AtomicBool::new(false);
    static CHOSEN: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    let list = chosen();
    let idle = list.is_empty();
    *CHOSEN.lock().unwrap_or_else(|p| p.into_inner()) = Some(list);
    if idle || ON.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let mut heard: HashMap<String, Heard> = HashMap::new();
        let mut last = Instant::now();
        loop {
            let want = {
                let g = CHOSEN.lock().unwrap_or_else(|p| p.into_inner());
                let list = g.clone().unwrap_or_default();
                if list.is_empty() {
                    ON.store(false, Ordering::SeqCst);
                    return;
                }
                list
            };
            let passed = last.elapsed().as_secs_f64().min(MAX_GAP);
            last = Instant::now();
            let now = imp::players().unwrap_or_else(|e| {
                crate::diag::warn(format!("[zenith] other players not readable: {e}"));
                Vec::new()
            });
            heard.retain(|id, _| now.iter().any(|p| &p.app == id));
            for p in now.iter().filter(|p| want.contains_key(&p.app)) {
                let h = heard.entry(p.app.clone()).or_default();
                if let Some(act) = h.step(p, passed, crate::now_secs()) {
                    send(p, act);
                }
            }
            std::thread::sleep(EVERY);
        }
    });
}

fn send(p: &Player, act: Act) {
    if crate::native_audio::is_private() {
        return;
    }
    let listen = Listen {
        artist: p.artist.clone(),
        track: p.title.clone(),
        album: (!p.album.is_empty()).then(|| p.album.clone()),
        duration: (p.length > 0.0).then_some(p.length.round() as u32),
        timestamp: match act {
            Act::Scrobble { began } => Some(began),
            Act::NowPlaying => None,
        },
        video_id: None,
        player: Some(p.name.clone()),
    };
    crate::rt::spawn(async move {
        match act {
            Act::NowPlaying => now_playing(listen).await,
            Act::Scrobble { .. } => scrobble(listen).await,
        }
    });
}

async fn now_playing(t: Listen) {
    if crate::prefs::plugin_on("lastfm-scrobbler") {
        let _ = crate::lastfm::lastfm_now_playing(t.clone()).await;
    }
    if crate::prefs::plugin_on("listenbrainz-scrobbler") {
        let _ = crate::listenbrainz::listenbrainz_now_playing(t).await;
    }
}

/// Odsłuchy z czasu bez sieci idą razem z następnym; przechowuje je tylko działający program.
async fn scrobble(t: Listen) {
    static FAILED: tokio::sync::Mutex<Vec<(&str, Listen)>> =
        tokio::sync::Mutex::const_new(Vec::new());
    let mut failed = FAILED.lock().await;
    let mut todo = std::mem::take(&mut *failed);
    todo.extend(["lastfm-scrobbler", "listenbrainz-scrobbler"].map(|s| (s, t.clone())));
    let mut refused: Vec<(&str, Listen)> = Vec::new();
    for (service, t) in todo {
        if !crate::prefs::plugin_on(service) {
            continue;
        }
        // po jednej odmowie bez sieci każdy następny czekałby kilkanaście sekund na to samo
        if refused.iter().any(|r| r.0 == service) {
            failed.push((service, t));
            continue;
        }
        let sent = match service {
            "lastfm-scrobbler" => crate::lastfm::lastfm_scrobble(t.clone()).await,
            _ => crate::listenbrainz::listenbrainz_submit(t.clone()).await,
        };
        if let Err(e) = sent {
            crate::diag::warn(format!(
                "[zenith] {service}: listen from another app kept: {e}"
            ));
            refused.push((service, t));
        }
    }
    // odrzucony czeka na końcu, żeby następnym razem nie zatrzymał reszty
    failed.extend(refused);
    let over = failed.len().saturating_sub(KEEP_FAILED);
    failed.drain(..over);
}

#[cfg(windows)]
mod imp {
    use super::Player;
    use windows::core::{Result, HSTRING};
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    use windows::Media::MediaPlaybackType;
    use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY};

    pub fn players() -> Result<Vec<Player>> {
        let own = own_ids();
        let sessions = Manager::RequestAsync()?.join()?.GetSessions()?;
        // program może zamknąć się w trakcie odczytu, wtedy pomijamy tylko jego
        Ok(sessions
            .into_iter()
            .filter_map(|s| read(&s).ok().flatten())
            .filter(|p| !own.contains(&p.app.to_lowercase()))
            .collect())
    }

    /// Nazwy, pod którymi system zna Zenitha: identyfikator aplikacji i plik programu.
    fn own_ids() -> Vec<String> {
        use windows::Win32::UI::Shell::GetCurrentProcessExplicitAppUserModelID;
        // SAFETY: funkcja nie ma warunków wstępnych, a zwrócony łańcuch zwalniamy niżej przez CoTaskMemFree
        let id = unsafe { GetCurrentProcessExplicitAppUserModelID() }
            .ok()
            .and_then(|p| {
                // SAFETY: p to łańcuch z zerem na końcu od systemu, czytany przed zwolnieniem
                let id = unsafe { p.to_string() }.ok();
                // SAFETY: p przydzielił system przez CoTaskMemAlloc i zwalniamy go dokładnie raz
                unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(p.0.cast())) };
                id
            });
        let exe = std::env::current_exe().ok();
        let exe = exe.and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned()));
        [id, exe]
            .into_iter()
            .flatten()
            .map(|s| s.to_lowercase())
            .collect()
    }

    fn read(s: &Session) -> Result<Option<Player>> {
        let state = s.GetPlaybackInfo()?;
        // filmy z odtwarzacza wideo; przeglądarki podają wszystko jako muzykę
        if let Ok(kind) = state.PlaybackType().and_then(|t| t.Value()) {
            if kind == MediaPlaybackType::Video || kind == MediaPlaybackType::Image {
                return Ok(None);
            }
        }
        let song = s.TryGetMediaPropertiesAsync()?.join()?;
        let time = s.GetTimelineProperties()?;
        let secs = |t: windows::Foundation::TimeSpan| t.Duration as f64 / 1e7;
        let app = s.SourceAppUserModelId()?.to_string();
        Ok(Some(Player {
            name: name(&app),
            title: song.Title()?.to_string().trim().into(),
            artist: song.Artist()?.to_string().trim().into(),
            album: song.AlbumTitle()?.to_string().trim().into(),
            length: secs(time.EndTime()?) - secs(time.StartTime()?),
            at: secs(time.Position()?),
            playing: state.PlaybackStatus()? == Status::Playing,
            app,
        }))
    }

    /// Nazwa z menu Start; identyfikator Firefoksa to sam ciąg cyfr, a programu bez skrótu plik .exe.
    fn name(app: &str) -> String {
        let path = HSTRING::from(format!("shell:AppsFolder\\{app}"));
        // SAFETY: path to żywy HSTRING, a None to dozwolony brak kontekstu wiązania
        let item: Result<IShellItem> = unsafe { SHCreateItemFromParsingName(&path, None) };
        // SAFETY: i to ważny IShellItem, a text czytamy przed zwolnieniem i zwalniamy raz przez CoTaskMemFree
        let shown = item.and_then(|i| unsafe {
            let text = i.GetDisplayName(SIGDN_NORMALDISPLAY)?;
            let name = text.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(text.0.cast()));
            Ok(name)
        });
        shown.ok().filter(|n| !n.is_empty()).unwrap_or_else(|| {
            let file = app.rsplit(['\\', '/']).next().unwrap_or(app);
            file.trim_end_matches(".exe").to_string()
        })
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::Player;
    use std::collections::HashMap;
    use zbus::blocking::{fdo::DBusProxy, Connection, Proxy};
    use zbus::zvariant::OwnedValue;

    const PREFIX: &str = "org.mpris.MediaPlayer2.";

    pub fn players() -> zbus::Result<Vec<Player>> {
        let conn = Connection::session()?;
        let names = DBusProxy::new(&conn)?.list_names()?;
        Ok(names
            .iter()
            .filter_map(|n| n.as_str().strip_prefix(PREFIX))
            // playerctld powtarza odtwarzacz, który i tak jest na liście
            .filter(|n| !n.starts_with("zenith") && *n != "playerctld")
            .filter_map(|n| read(&conn, n).ok())
            .collect())
    }

    fn read(conn: &Connection, bus: &str) -> zbus::Result<Player> {
        let dest = format!("{PREFIX}{bus}");
        let at =
            |face: &'static str| Proxy::new(conn, dest.clone(), "/org/mpris/MediaPlayer2", face);
        let player = at("org.mpris.MediaPlayer2.Player")?;
        let meta: HashMap<String, OwnedValue> = player.get_property("Metadata")?;
        let text = |key: &str| {
            let v = meta.get(key).and_then(|v| v.try_clone().ok());
            v.and_then(|v| String::try_from(v).ok()).unwrap_or_default()
        };
        let artists = meta.get("xesam:artist").and_then(|v| v.try_clone().ok());
        let artists = artists.and_then(|v| Vec::<String>::try_from(v).ok());
        // długość bywa i64, i u64, zależnie od programu
        let length = meta.get("mpris:length").map_or(0.0, |v| {
            i64::try_from(v).map_or_else(|_| u64::try_from(v).unwrap_or(0) as f64, |n| n as f64)
        });
        let status: String = player.get_property("PlaybackStatus")?;
        // kolejne okna tej samej przeglądarki różnią się tylko końcówką nazwy
        let app = bus.split(".instance").next().unwrap_or(bus).to_string();
        Ok(Player {
            name: at("org.mpris.MediaPlayer2")?
                .get_property("Identity")
                .unwrap_or_else(|_| app.clone()),
            title: text("xesam:title").trim().into(),
            artist: artists.unwrap_or_default().join(", ").trim().into(),
            album: text("xesam:album").trim().into(),
            length: length / 1e6,
            at: player.get_property::<i64>("Position").unwrap_or(0) as f64 / 1e6,
            playing: status == "Playing",
            app,
        })
    }
}

/// macOS nie udostępnia programom tego, co gra w innych.
#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub fn players() -> Result<Vec<super::Player>, String> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, length: f64, at: f64, playing: bool) -> Player {
        Player {
            title: title.into(),
            artist: "Band".into(),
            length,
            at,
            playing,
            ..Player::default()
        }
    }

    /// Odczyty co 5 s; zwraca to, co w ich trakcie wyszło na serwisy.
    fn run(h: &mut Heard, steps: &[Player]) -> Vec<Act> {
        let acts = steps.iter().enumerate();
        acts.filter_map(|(i, p)| h.step(p, 5.0, 100 + 5 * i as u64))
            .collect()
    }

    #[test]
    fn half_of_a_song_counts_once_and_a_replay_counts_again() {
        let mut h = Heard::default();
        let play: Vec<_> = (0..20)
            .map(|i| song("A", 100.0, i as f64 * 5.0, true))
            .collect();
        let first = [Act::NowPlaying, Act::Scrobble { began: 100 }];
        assert_eq!(run(&mut h, &play), first);
        assert_eq!(run(&mut h, &play), first);
    }

    #[test]
    fn pauses_skips_and_adverts_are_not_listening() {
        let mut h = Heard::default();
        let paused: Vec<_> = (0..40).map(|_| song("A", 100.0, 10.0, false)).collect();
        assert_eq!(run(&mut h, &paused), []);
        let skipped: Vec<_> = (0..9)
            .map(|i| song("B", 100.0, i as f64 * 5.0, true))
            .collect();
        assert_eq!(run(&mut h, &skipped), [Act::NowPlaying]);
        let advert: Vec<_> = (0..9).map(|_| song("Ad", 30.0, 0.0, true)).collect();
        assert_eq!(run(&mut h, &advert), []);
        // strumień bez długości liczy się po czterech minutach
        let radio: Vec<_> = (0..60).map(|_| song("C", 0.0, 0.0, true)).collect();
        assert_eq!(run(&mut h, &radio).len(), 2);
        assert_eq!(h.secs, 295.0);
    }
}
