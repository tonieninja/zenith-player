// Pasek odtwarzacza: stan z silnika, odświeżany wtedy, gdy postęp przesunie się o piksel.
use crate::covers;
use crate::ui::{AppWindow, Lyrics, Nav, Now};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode};
use std::cell::RefCell;
use std::time::Duration;
use zenith_player_lib::native_audio::{self as na, headless};
use zenith_player_lib::{self as zp, prefs};

#[derive(Default)]
struct Shown {
    id: String,
    cover_url: String,
}

thread_local! {
    static TICK: Timer = Timer::default();
    static SHOWN: RefCell<Shown> = RefCell::new(Shown::default());
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::new(slint::Weak::default());
}

pub fn clock(t: f64) -> String {
    if !t.is_finite() || t < 0.0 {
        return "0:00".into();
    }
    let s = t as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Ząbek kółka w px Slinta: na Windows łatka backendu liczy jak Chromium (100 px przy 3 liniach), gdzie indziej 60.
const NOTCH_PX: f64 = if cfg!(windows) { 100.0 } else { 60.0 };

/// Dodatnie w górę.
pub fn wheel_volume(current: f64, delta_px: f64, fine: bool, step: f64) -> f64 {
    let notches = delta_px / NOTCH_PX;
    if notches == 0.0 {
        return current;
    }
    let n = if notches.abs() >= 0.4 {
        notches.signum() * notches.abs().round().max(1.0)
    } else {
        notches
    };
    let step = if fine { 0.01 } else { step };
    ((current + n * step).clamp(0.0, 1.0) * 1000.0).round() / 1000.0
}

/// Do następnej zmiany na ekranie: sekundy w zegarze albo piksela wypełnienia. Piksele idą równymi częściami sekundy,
/// bo każda zmiana to osobne przerysowanie paska.
pub fn next_tick(t: f64, d: f64, track_px: f64, playing: bool) -> Duration {
    if !playing || !t.is_finite() {
        return Duration::from_millis(500);
    }
    let parts = if d > 0.0 { (track_px / d).round().clamp(1.0, 60.0) } else { 1.0 };
    Duration::from_secs_f64((((t * parts).floor() + 1.0) / parts - t).clamp(0.016, 1.0))
}

fn saved(key: &str) -> Option<String> {
    prefs::value(key)
}

/// „1” albo „0”, bez zapisu obowiązuje domyślna wartość.
fn flag(key: &str, fallback: bool) -> bool {
    saved(key).map_or(fallback, |v| v == "1")
}

fn unit(key: &str) -> Option<f64> {
    saved(key)?
        .parse()
        .ok()
        .filter(|v: &f64| v.is_finite() && (0.0..=1.0).contains(v))
}

/// None zostawia głośność silnika.
fn startup_volume() -> Option<f64> {
    // zapisane położenie suwaka na dawnej krzywej (liniowej albo sześciennej) ma po aktualizacji grać tak samo głośno
    let curve = saved("zenith_volume_curve");
    if curve.as_deref() != Some("2") {
        let was = if curve.is_none() { 1.0 } else { 3.0 };
        for key in ["zenith_volume", "zenith_volume_fixed"] {
            if let Some(v) = unit(key).filter(|v| *v > 0.0) {
                prefs::put(key, &na::volume_from(v, was).to_string());
            }
        }
        prefs::put("zenith_volume_curve", "2");
    }
    let fixed_on = saved("zenith_volume_fixed_on").as_deref() == Some("1");
    if flag("zenith_remember_volume", !fixed_on) {
        unit("zenith_volume").filter(|v| *v > 0.0)
    } else {
        Some(unit("zenith_volume_fixed").unwrap_or(0.5))
    }
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

/// Rozmyta ikona pod poświatę trybu (sigma 4 px); biała, kolor nadaje Slint.
fn glow(svg: &[u8], size: f32, scale: f32) -> Option<Image> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).ok()?;
    // obraz ma dwa razy większy bok niż ikona, tak jak w player.slint
    let px = (size * 2.0 * scale).round() as u32;
    let mut map = tiny_skia::Pixmap::new(px, px)?;
    let k = size * scale / tree.size().width();
    let off = size * scale / 2.0;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_row(k, 0.0, 0.0, k, off, off),
        &mut map.as_mut(),
    );
    let alpha: Vec<f32> = map.pixels().iter().map(|p| p.alpha() as f32).collect();
    let blurred = crate::blur::gauss(&alpha, px as usize, px as usize, 4.0 * scale);
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(px, px);
    for (o, a) in buf.make_mut_slice().iter_mut().zip(blurred) {
        *o = Rgba8Pixel::new(255, 255, 255, a.round().clamp(0.0, 255.0) as u8);
    }
    Some(Image::from_rgba8(buf))
}

pub fn set_glows(w: &AppWindow) {
    let scale = w.window().scale_factor();
    let now = w.global::<Now>();
    let icon = |svg: &[u8]| glow(svg, 18.0, scale).unwrap_or_default();
    now.set_glow_shuffle(icon(include_bytes!("../ui/icons/shuffle.svg")));
    now.set_glow_repeat(icon(include_bytes!("../ui/icons/repeat.svg")));
    now.set_glow_repeat_one(icon(include_bytes!("../ui/icons/repeat-1.svg")));
}

fn load_cover(url: String, px: u32) {
    zp::rt::spawn(async move {
        let (bytes, lost) = covers::get(px, url.clone()).await;
        let rgba = bytes.and_then(|b| Some(image::load_from_memory(&b).ok()?.into_rgba8()));
        // okładka zmniejszona do 32 × 32 daje kolor motywu
        let color = rgba.as_ref().and_then(|r| {
            let small = image::imageops::resize(r, 32, 32, image::imageops::FilterType::Triangle);
            crate::appearance::cover_color(small.as_raw()).map(|c| (c, crate::appearance::second_color(small.as_raw())))
        });
        let img = rgba.map(|r| {
            SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(r.as_raw(), r.width(), r.height())
        });
        let _ = slint::invoke_from_event_loop(move || {
            // inny utwór zdążył zacząć grać, zanim okładka doszła
            if SHOWN.with(|s| s.borrow().cover_url != url) {
                return;
            }
            crate::appearance::set_cover(color.map(|c| c.0), color.and_then(|c| c.1));
            with_window(|w| {
                let now = w.global::<Now>();
                now.set_has_cover(true);
                now.set_cover(match img {
                    Some(buf) => Image::from_rgba8(buf),
                    None => Image::from_rgb8(covers::stub(px, px)),
                });
            });
            if lost {
                covers::later(move || {
                    if SHOWN.with(|s| s.borrow().cover_url == url) {
                        load_cover(url, px);
                    }
                });
            }
        });
    });
}

fn refresh(w: &AppWindow) -> Duration {
    let snap = headless::shown_snapshot();
    let now = w.global::<Now>();
    let track = headless::current_track();
    let id = track["id"].as_str().unwrap_or("").to_string();
    let changed = SHOWN.with(|s| s.borrow().id != id);
    if changed {
        now.set_has_track(track.is_object());
        now.set_title(track["title"].as_str().unwrap_or("").into());
        now.set_track_id(id.as_str().into());
        crate::effects::track_changed();
        crate::resume::note(&id);
        let episode = crate::episode::is_episode(&track);
        now.set_episode(episode);
        crate::effects::song(w, &id, episode);
        now.set_explicit(track["explicit"].as_bool().unwrap_or(false));
        now.set_can_save(crate::playerview::can_download(&id));
        let url = covers::url(&track, covers::Size::Small);
        let px = if w.window().scale_factor() * 56.0 > 120.0 {
            240
        } else {
            120
        };
        now.set_has_cover(false);
        if track.is_object() {
            load_cover(url.clone(), px);
        }
        SHOWN.with(|s| *s.borrow_mut() = Shown { id, cover_url: url });
    }
    // stacja na żywo podaje tu lecący utwór, więc napis zmienia się bez zmiany id
    let artist = track["artist"].as_str().unwrap_or("");
    set_if(now.get_artist() != artist, || now.set_artist(artist.into()));
    // ten sam utwór puszczony z innej listy zmienia tylko podpis
    let from = headless::plan_value("playingFrom");
    let from = from.as_str().unwrap_or("");
    set_if(now.get_from() != from, || now.set_from(from.into()));
    let link = headless::plan_value("playingFromId").as_str().is_some_and(|id| !id.is_empty());
    set_if(now.get_from_link() != link, || now.set_from_link(link));
    let spotify = track["spotify"].as_str().unwrap_or("");
    set_if(now.get_from_id() != spotify, || now.set_from_id(spotify.into()));
    let caption = crate::notices::title(&track);
    set_if(w.get_caption() != caption.as_str(), || w.set_caption(caption.into()));
    crate::playerview::on_tick(w, &track);
    crate::lyricsview::on_tick(w, &track);
    let l = w.global::<Lyrics>();
    if l.get_state() == 1 && w.global::<Nav>().get_tab() == "player" {
        let line = crate::lyricsview::mini_lines().0.cur;
        set_if(l.get_line() != line.as_str(), || l.set_line(line.into()));
    }
    crate::episode::on_tick(w, &track);
    crate::queue::on_tick(w);
    let t = headless::shown_position(&snap);
    let d = length(&snap, &track).unwrap_or(0.0);
    // wybrany utwór udaje źródło, zanim przyjdzie jego strumień; długości jeszcze wtedy nie ma
    let waits = snap.buffering && snap.d.is_none();
    crate::episode::progress(&track, t, d, snap.has_source && !waits);
    crate::fileformat::on_tick(w, track["id"].as_str().unwrap_or(""));
    let playing = !snap.paused && snap.has_source;
    set_if(now.get_playing() != playing, || {
        now.set_playing(playing);
        crate::sound::pad_led();
    });
    // pętla potrzebuje długości utworu, bo B liczy się od czasu odtwarzania
    let fx = w.global::<crate::ui::Fx>();
    let can_loop = d > 0.0 && snap.has_source;
    set_if(fx.get_can_loop() != can_loop, || fx.set_can_loop(can_loop));
    set_if(now.get_buffering() != snap.buffering, || {
        now.set_buffering(snap.buffering)
    });
    let progress = if d > 0.0 {
        (t / d).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    // ułamek piksela nie zmienia obrazu, a każde ustawienie to przerysowanie paska
    let px = now.get_track_w().max(1.0);
    if (now.get_progress() * px).round() != (progress * px).round() {
        now.set_progress(progress);
    }
    set_if(now.get_duration() != d as f32, || {
        now.set_duration(d as f32);
        crate::comments::on_duration();
    });
    crate::marks::sync(w, track["id"].as_str().unwrap_or(""), d);
    crate::wave::sync(w, &snap, d);
    let time = clock(t);
    set_if(now.get_time_text() != time.as_str(), || {
        now.set_time_text(time.into())
    });
    let end = match (now.get_remaining(), d > 0.0) {
        (true, true) => format!("-{}", clock((d - t).max(0.0))),
        (_, true) => clock(d),
        _ if zp::live::is_id(track["id"].as_str().unwrap_or("")) => String::new(),
        _ => "0:00".into(),
    };
    set_if(now.get_end_text() != end.as_str(), || {
        now.set_end_text(end.into())
    });
    let (volume, muted) = shown_volume();
    let volume = volume as f32;
    set_if(now.get_volume() != volume, || now.set_volume(volume));
    set_if(now.get_muted() != muted, || {
        now.set_muted(muted);
        // zapis tutaj, bo wyciszenie zdejmuje też suwak, zasobnik i skrót globalny
        if zp::cast_live().is_none() {
            prefs::put_later("zenith_muted", if muted { "1" } else { "0" });
        }
    });
    let (after, left) = na::sleep_now();
    let sleep_on = after.is_some() || left > 0;
    // pozostałe minuty w górę
    let mins = match after {
        None if left > 0 => left.div_ceil(60).to_string(),
        _ => String::new(),
    };
    let sleep = match &after {
        Some(kind) => zp::i18n::current()
            .get(match kind.as_str() {
                "queue" => "sleepStopsAtQueueEnd",
                "album" => "sleepStopsAtAlbumEnd",
                _ => "sleepStopsAfterTrack",
            })
            .to_string(),
        None if left > 0 => zp::i18n::current().get("sleepStopsIn").replace("{n}", &mins),
        None => String::new(),
    };
    set_if(now.get_sleep_label() != sleep.as_str(), || now.set_sleep_label(sleep.into()));
    set_if(now.get_sleep_on() != sleep_on, || {
        now.set_sleep_on(sleep_on)
    });
    set_if(now.get_sleep_left() != mins.as_str(), || {
        now.set_sleep_left(mins.into())
    });
    let shuffle = headless::plan_value("shuffle").as_bool().unwrap_or(false);
    set_if(now.get_shuffle() != shuffle, || now.set_shuffle(shuffle));
    let mix = crate::play::mix(shuffle);
    set_if(now.get_mix() != mix, || now.set_mix(mix));
    let mode = headless::plan_value("loopMode");
    let mode = mode
        .as_str()
        .filter(|m| ["all", "one"].contains(m))
        .unwrap_or("off");
    set_if(now.get_loop_mode() != mode, || {
        now.set_loop_mode(mode.into())
    });
    #[cfg(windows)]
    crate::taskbar::tick(w, playing, t, d);
    crate::place::tick(w);
    crate::mini::refresh(w);
    crate::quick::refresh(w);
    crate::overlay::refresh(w);
    crate::visualizer::refresh(w);
    crate::video::sync();
    crate::cinema::tick(w);
    crate::cinema::announce(w, t, d);
    next_tick(t, d, px as f64, playing)
}

fn set_if(changed: bool, set: impl FnOnce()) {
    if changed {
        set();
    }
}

fn tick() {
    let mut wait = Duration::from_millis(500);
    with_window(|w| wait = refresh(w));
    // schowane okno nie rysuje, więc wystarczy rzadko sprawdzić, czy wróciło
    if !crate::engine::visible() && !crate::mini::shown() && !crate::quick::shown() {
        wait = Duration::from_secs(1);
    }
    TICK.with(|t| t.start(TimerMode::SingleShot, wait, tick));
}

/// Odświeża pasek od razu po własnym kliknięciu, bez czekania na zegar.
pub fn poke() {
    TICK.with(|t| t.start(TimerMode::SingleShot, Duration::ZERO, tick));
}

/// Po starcie źródło nie jest jeszcze wczytane, więc długość zna tylko utwór.
fn length(snap: &na::Snapshot, track: &serde_json::Value) -> Option<f64> {
    snap.d.or_else(|| track["durationSec"].as_f64())
}

/// Miejsce w utworze podane jako część jego długości; audycja na żywo jej nie ma.
pub fn seek_part(part: f64) {
    if let Some(d) = length(&headless::shown_snapshot(), &headless::current_track()).filter(|d| *d > 0.0) {
        // action zna telewizor: przy castowaniu przewija tam, a nie lokalny silnik
        headless::action(&format!("seek:{}", part * d));
        poke();
    }
}

pub fn on_action(a: &str) {
    match a {
        "toggle-play" | "next" | "prev" | "mute" => zp::tray_action(a),
        "cycle-loop" => {
            let next = match headless::plan_value("loopMode").as_str() {
                Some("all") => "one",
                Some("one") => "off",
                _ => "all",
            };
            headless::action(&format!("loop:{next}"));
            prefs::put_later("zenith_loop_mode", next);
        }
        "toggle-remaining" => with_window(|w| {
            let now = w.global::<Now>();
            let on = !now.get_remaining();
            now.set_remaining(on);
            prefs::put_later("zenith_show_remaining", if on { "1" } else { "0" });
        }),
        "save" => crate::favorites::toggle(),
        "artist" => with_window(|w| crate::trackmenu::pick_artist(w, &headless::current_track(), None)),
        "from" => crate::play::open_from(),
        "open-player" => with_window(crate::playerview::open),
        "toggle-player" => with_window(crate::playerview::toggle),
        "queue" => with_window(crate::queue::toggle),
        "shuffle" => crate::play::toggle_shuffle(),
        "shuffle-mix" => crate::play::press_shuffle(),
        // PlayerBar jump: od pokazanej pozycji, w granicach utworu; action przewija też telewizor przy castowaniu
        j if j.starts_with("jump:") => {
            let by: f64 = j[5..].parse().unwrap_or(0.0);
            let snap = headless::shown_snapshot();
            let end = length(&snap, &headless::current_track()).filter(|d| *d > 0.0).unwrap_or(f64::INFINITY);
            headless::action(&format!("seek:{}", (headless::shown_position(&snap) + by).clamp(0.0, end)));
        }
        "mini" => crate::settings::toggle_entry("mini-player"),
        _ => {}
    }
    poke();
}

/// Prędkość odcinka: każdy stopień mówi, ile potrwa reszta, więc wybór nie wymaga liczenia w głowie.
fn speed_menu(w: &AppWindow, anchor: [f32; 4]) {
    if crate::menu::is_open("speed") {
        return crate::menu::close(w);
    }
    let snap = headless::shown_snapshot();
    let left = length(&snap, &headless::current_track())
        .map_or(0.0, |d| (d - headless::shown_position(&snap)).max(0.0));
    let head = zp::i18n::current().get("episodeSpeedMenu").to_string();
    let now = crate::effects::speed();
    let items = crate::effects::SPEEDS
        .iter()
        .map(|s| crate::ui::MenuItem {
            key: s.to_string().into(),
            section: head.as_str().into(),
            label: format!("{s}×").into(),
            hint: if left > 0.0 { clock(left / s) } else { String::new() }.into(),
            mark: (s - now).abs() < 1e-9,
            danger: false,
        })
        .collect();
    crate::menu::open(w, "speed", anchor, items, |w, key| {
        crate::effects::set_rate(w, key.parse().unwrap_or(1.0));
    });
}

const SLEEP_MINUTES: [u64; 7] = [5, 15, 30, 45, 60, 90, 120];

/// Minuty, po utworze, na końcu albumu i kolejki; „Wyłącz” tylko przy włączonym.
fn sleep_menu(w: &AppWindow, anchor: [f32; 4]) {
    if crate::menu::is_open("sleep") {
        return crate::menu::close(w);
    }
    let t = zp::i18n::current();
    let item = |key: String, label: String, danger: bool| crate::ui::MenuItem {
        key: key.into(),
        label: label.into(),
        danger,
        ..Default::default()
    };
    let mut items: Vec<_> = SLEEP_MINUTES
        .iter()
        .map(|m| {
            item(
                m.to_string(),
                format!("{m} {}", t.get("minutesShort")),
                false,
            )
        })
        .collect();
    items.push(item("track".into(), t.get("sleepAfterTrack").into(), false));
    if headless::album_goes_on() {
        items.push(item("album".into(), t.get("sleepAtAlbumEnd").into(), false));
    }
    items.push(item("queue".into(), t.get("sleepAtQueueEnd").into(), false));
    let (after, left) = na::sleep_now();
    if after.is_some() || left > 0 {
        items.push(item("off".into(), t.get("sleepOff").into(), true));
    }
    crate::menu::open(w, "sleep", anchor, items, |_, key| {
        let v = match key {
            "track" | "album" | "queue" => serde_json::json!({ "kind": key }),
            "off" => serde_json::Value::Null,
            m => {
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as u64);
                let mins: u64 = m.parse().unwrap_or(0);
                serde_json::json!({ "kind": "time", "endsAt": now_ms + mins * 60_000 })
            }
        };
        na::set_sleep_native(v);
        poke();
    });
}

/// Skróty głośności: krok od bieżącej wartości, zapisany jak po puszczeniu suwaka.
/// `way`: 1 głośniej, -1 ciszej.
pub fn step_volume(way: f64) {
    set_volume(shown_volume().0 + way * crate::plugin_opts::level("volume-step:keys"), true);
}

/// Głośność i wyciszenie, które słychać: przy castowaniu telewizora, a nie komputera.
pub fn shown_volume() -> (f64, bool) {
    match zp::cast_live() {
        Some(c) => (c.volume, c.muted),
        None => (na::master_volume(), na::zaudio_snapshot().muted),
    }
}

pub fn set_volume(v: f64, commit: bool) {
    let v = v.clamp(0.0, 1.0);
    let casting = zp::cast_live().is_some();
    if commit {
        headless::action(&format!("volume:{v}"));
        if !casting {
            prefs::put_later("zenith_volume", v.to_string());
        }
    } else if !casting {
        // przeciąganie: sama głośność, bez panelu multimediów i zapisu przy każdym ruchu
        na::zaudio_cmd(na::Cmd::Volume { v });
        if v > 0.0 && na::zaudio_snapshot().muted {
            na::zaudio_cmd(na::Cmd::Muted { m: false });
        }
    }
    with_window(|w| w.global::<Now>().set_volume(v as f32));
    poke();
}

pub fn install(w: &AppWindow, measuring: bool) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let now = w.global::<Now>();
    if !measuring {
        if let Some(v) = startup_volume() {
            na::zaudio_cmd(na::Cmd::Volume { v });
        }
        if flag("zenith_remember_muted", false) && saved("zenith_muted").as_deref() == Some("1") {
            na::zaudio_cmd(na::Cmd::Muted { m: true });
        }
    }
    now.set_remaining(
        flag("zenith_remember_remaining", true)
            && saved("zenith_show_remaining").as_deref() == Some("1"),
    );
    set_glows(w);
    now.on_action(|a| on_action(&a));
    let weak = w.as_weak();
    now.on_menu(move |id, x, y, wd, h| {
        let Some(w) = weak.upgrade() else { return };
        match id.as_str() {
            "sleep" => sleep_menu(&w, [x, y, wd, h]),
            "speed" => speed_menu(&w, [x, y, wd, h]),
            "effects" => crate::effects::toggle(&w, [x, y, wd, h]),
            "cast" => crate::cast::menu(&w, [x, y, wd, h]),
            _ => {}
        }
    });
    now.on_seek(|f| seek_part(f.into()));
    now.on_set_volume(|v, commit| set_volume(v as f64, commit));
    now.on_wheel_volume(|delta, fine| {
        let (volume, muted) = shown_volume();
        let cur = if muted { 0.0 } else { volume };
        let next = wheel_volume(cur, delta as f64, fine, crate::plugin_opts::level("volume-step:wheel"));
        if next != cur {
            set_volume(next, true);
        }
    });
    poke();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_matches_the_web_player() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(59.9), "0:59");
        assert_eq!(clock(125.0), "2:05");
        assert_eq!(clock(3600.0 + 61.0), "1:01:01");
        assert_eq!(clock(f64::NAN), "0:00");
    }

    #[test]
    fn one_wheel_notch_is_two_percent_and_shift_is_one() {
        assert_eq!(wheel_volume(0.5, NOTCH_PX, false, 0.02), 0.52);
        assert_eq!(wheel_volume(0.5, -NOTCH_PX, true, 0.02), 0.49);
        assert_eq!(wheel_volume(0.99, 3.0 * NOTCH_PX, false, 0.02), 1.0);
        // touchpad: drobne przesunięcia zmieniają głośność proporcjonalnie
        assert_eq!(wheel_volume(0.5, NOTCH_PX / 10.0, false, 0.02), 0.502);
    }

    #[test]
    fn the_bar_wakes_once_per_pixel_or_second() {
        // 2 min na 480 px: piksel co 250 ms
        assert_eq!(
            next_tick(10.0, 120.0, 480.0, true),
            Duration::from_millis(250)
        );
        // długi utwór na wąskim torze: zegar sekundowy wygrywa
        assert_eq!(
            next_tick(10.5, 3600.0, 200.0, true),
            Duration::from_millis(500)
        );
        // piksel co 0,4 s i sekunda razem to dwa rysowania, a nie trzy i pół
        assert_eq!(next_tick(10.4, 200.0, 480.0, true), Duration::from_millis(100));
        assert_eq!(
            next_tick(0.0, 0.0, 480.0, false),
            Duration::from_millis(500)
        );
    }
}
