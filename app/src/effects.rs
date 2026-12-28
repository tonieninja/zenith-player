// Tempo, tonacja, pogłos i pętla A-B.
use crate::ui::{AppWindow, Fx};
use serde_json::{json, Map, Value};
use slint::{ComponentHandle, Model};
use std::cell::{Cell, RefCell};
use zenith_player_lib::native_audio::{self as na, Cmd};
use zenith_player_lib::{self as zp, prefs};

pub const SPEEDS: [f64; 8] = [0.75, 0.85, 1.0, 1.15, 1.25, 1.5, 1.75, 2.0];
pub const PITCHES: [f64; 13] = [-6., -5., -4., -3., -2., -1., 0., 1., 2., 3., 4., 5., 6.];
pub const REVERBS: [f64; 4] = [0.0, 0.12, 0.22, 0.35];
const KEYS: [&str; 3] = [
    "zenith_playback_speed",
    "zenith_playback_pitch",
    "zenith_playback_reverb",
];
/// Własne efekty utworów: id, a pod nim prędkość, wysokość, pogłos i numer sceny.
const SONGS: &str = "zenith_song_effects";
/// Prędkość odcinków osobno: podcast na 1,5× nie może przyspieszać następnej piosenki.
pub const EPISODE_SPEED: &str = "zenith_episode_speed";
// dawny gramofon: tempo i wysokość razem
const PRESETS: [(&str, [f64; 3]); 5] = [
    ("normal", [1.0, 0.0, 0.0]),
    ("slowed", [0.85, -3.0, 0.35]),
    ("nightcore", [1.25, 4.0, 0.0]),
    ("sped-up", [1.15, 2.0, 0.0]),
    ("vaporwave", [0.75, -5.0, 0.22]),
];
/// Numer sceny w silniku to miejsce na tej liście; łączy się z każdym tempem i pogłosem.
const SCENES: [&str; 5] = ["", "8d", "party", "radio", "bass"];
const SCENE_KEY: &str = "zenith_playback_scene";
// krótszego fragmentu silnik nie zapętli
const AB_MIN: f64 = 0.2;

thread_local! {
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    // speed, pitch, reverb jako wartości, nie stopnie
    static NOW: Cell<[f64; 3]> = const { Cell::new([1.0, 0.0, 0.0]) };
    static SCENE: Cell<&'static str> = const { Cell::new("") };
    static EPISODE: Cell<bool> = const { Cell::new(false) };
    static ID: RefCell<String> = const { RefCell::new(String::new()) };
    static OWN: Cell<bool> = const { Cell::new(false) };
    // wspólne efekty z początku utworu: do nich wracają pozostałe, gdy ten dostaje własne
    static BASE: Cell<([f64; 3], &'static str)> = const { Cell::new(([1.0, 0.0, 0.0], "")) };
    static AB: Cell<(Option<f64>, Option<f64>)> = const { Cell::new((None, None)) };
    static ANCHOR: Cell<[f32; 4]> = const { Cell::new([0.0; 4]) };
}

fn steps(i: usize) -> &'static [f64] {
    match i {
        0 => &SPEEDS,
        1 => &PITCHES,
        _ => &REVERBS,
    }
}

fn index_of(list: &[f64], v: f64) -> usize {
    list.iter().position(|x| (x - v).abs() < 1e-9).unwrap_or(0)
}

/// Nazwa presetu z dokładnie tymi trzema wartościami, inaczej „custom”.
pub fn preset_of(v: [f64; 3]) -> &'static str {
    PRESETS
        .iter()
        .find(|(_, p)| p.iter().zip(v).all(|(a, b)| (a - b).abs() < 1e-9))
        .map_or("custom", |(n, _)| n)
}

/// read: zapisana wartość tylko z listy dozwolonych stopni, inaczej domyślna.
fn read() -> [f64; 3] {
    allowed(keys().map(|key| prefs::value(key).and_then(|s| s.parse().ok())))
}

fn allowed(v: [Option<f64>; 3]) -> [f64; 3] {
    let mut out = PRESETS[0].1;
    for (i, v) in v.into_iter().enumerate() {
        if let Some(v) = v.filter(|v| steps(i).iter().any(|x| (x - v).abs() < 1e-9)) {
            out[i] = v;
        }
    }
    out
}

fn songs() -> Map<String, Value> {
    prefs::value(SONGS).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

fn own_of(songs: &Map<String, Value>, id: &str) -> Option<([f64; 3], &'static str)> {
    let v = songs.get(id)?.as_array()?;
    let at = |i: usize| v.get(i).and_then(Value::as_f64);
    let scene = SCENES.get(at(3).unwrap_or(0.0) as usize).copied().unwrap_or("");
    Some((allowed([at(0), at(1), at(2)]), scene))
}

fn shared() -> ([f64; 3], &'static str) {
    let name = prefs::value(SCENE_KEY).unwrap_or_default();
    (read(), SCENES.into_iter().find(|s| *s == name).unwrap_or(""))
}

/// Zmienione efekty zapisuje utworowi, który ma własne, a bez nich wszystkim.
fn keep() {
    let (v, scene) = (NOW.get(), SCENE.get());
    if !OWN.get() {
        return keep_shared(v, scene);
    }
    let mut all = songs();
    let n = SCENES.iter().position(|s| *s == scene).unwrap_or(0);
    all.insert(ID.with_borrow(String::clone), json!([v[0], v[1], v[2], n]));
    prefs::put_later(SONGS, Value::Object(all).to_string());
}

fn keep_shared(v: [f64; 3], scene: &str) {
    for (k, x) in keys().into_iter().zip(v) {
        prefs::put_later(k, x.to_string());
    }
    prefs::put_later(SCENE_KEY, scene);
}

/// „Tylko dla tego utworu”: włączone zabiera utworowi to, co słychać, wyłączone oddaje mu wspólne efekty.
fn toggle_own(w: &AppWindow) {
    if EPISODE.get() || ID.with_borrow(String::is_empty) {
        return;
    }
    if OWN.replace(!OWN.get()) {
        let mut all = songs();
        all.remove(&ID.with_borrow(String::clone));
        prefs::put_later(SONGS, Value::Object(all).to_string());
        switch(shared());
    } else {
        let (v, scene) = BASE.get();
        keep_shared(v, scene);
        keep();
    }
    show(w);
    crate::player::poke();
}

fn switch((v, scene): ([f64; 3], &'static str)) {
    if NOW.replace(v) != v {
        apply(v);
    }
    if SCENE.get() != scene {
        apply_scene(scene);
    }
}

fn keys() -> [&'static str; 3] {
    let [speed, pitch, reverb] = KEYS;
    [if EPISODE.get() { EPISODE_SPEED } else { speed }, pitch, reverb]
}

pub fn speed() -> f64 {
    NOW.get()[0]
}

/// Przycinanie ciszy włączone tylko dla odcinków i właśnie gra odcinek.
pub fn trims_episode() -> bool {
    EPISODE.get() && crate::sound::flag("zenith_episode_silence", false)
}

/// Nowy utwór wraca do swoich efektów; odcinek ma osobną prędkość i osobne przycinanie ciszy.
pub fn song(w: &AppWindow, id: &str, episode: bool) {
    let flipped = EPISODE.replace(episode) != episode;
    ID.set(id.to_string());
    let own = own_of(&songs(), id).filter(|_| !episode);
    let had = OWN.replace(own.is_some());
    if flipped || had || own.is_some() {
        switch(own.unwrap_or_else(shared));
    }
    BASE.set(shared());
    if flipped {
        episode_options(w);
    }
    show(w);
}

/// Długość skoków na przyciskach odcinka i przycinanie ciszy, po starcie i po zmianie w ustawieniach.
pub fn episode_options(w: &AppWindow) {
    let t = zp::i18n::current();
    let [back, forward] = crate::plugin_opts::episode_steps();
    let now = w.global::<crate::ui::Now>();
    now.set_jump_back(back);
    now.set_jump_forward(forward);
    now.set_jump_back_label(t.get("seekBackBy").replace("{n}", &back.to_string()).into());
    now.set_jump_forward_label(t.get("seekForwardBy").replace("{n}", &forward.to_string()).into());
    crate::sound::skip_silence();
}

fn apply(v: [f64; 3]) {
    na::zaudio_cmd(Cmd::Rate { r: v[0] });
    na::zaudio_cmd(Cmd::Pitch { semitones: v[1] });
    na::zaudio_cmd(Cmd::Reverb { wet: v[2] });
}

fn signed(n: f64) -> String {
    match n {
        n if n > 0.0 => format!("+{n}"),
        n if n < 0.0 => format!("−{}", -n),
        _ => "0".into(),
    }
}

fn show(w: &AppWindow) {
    let v = NOW.get();
    let fx = w.global::<Fx>();
    let t = zp::i18n::current();
    fx.set_speed(index_of(&SPEEDS, v[0]) as i32);
    fx.set_pitch(index_of(&PITCHES, v[1]) as i32);
    fx.set_reverb(index_of(&REVERBS, v[2]) as i32);
    fx.set_speed_text(format!("{}×", v[0]).into());
    let label = format!("{}: {}×", t.get("episodeSpeed"), v[0]);
    w.global::<crate::ui::Now>().set_speed_label(label.into());
    fx.set_pitch_text(signed(v[1]).into());
    let names = ["reverbOff", "reverbLight", "reverbMedium", "reverbStrong"];
    fx.set_reverb_text(t.get(names[index_of(&REVERBS, v[2])]).into());
    let scene = SCENE.get();
    // „Zwykły” świeci tylko wtedy, gdy nic nie zmienia dźwięku
    let preset = preset_of(v);
    fx.set_preset(if preset == "normal" && !scene.is_empty() { "custom" } else { preset }.into());
    fx.set_scene(scene.into());
    fx.set_own(OWN.get());
    fx.set_own_can(!EPISODE.get() && ID.with_borrow(|id| !id.is_empty()));
    show_loop(w);
    crate::practice::show(w);
}

fn phase() -> &'static str {
    match AB.get() {
        (Some(_), Some(_)) => "ab",
        (Some(_), None) => "a",
        _ => "off",
    }
}

fn show_loop(w: &AppWindow) {
    let fx = w.global::<Fx>();
    let d = na::zaudio_snapshot().d.unwrap_or(0.0);
    let (a, b) = AB.get();
    let frac = |x: Option<f64>| x.filter(|_| d > 0.0).map_or(0.0, |x| (x / d) as f32);
    fx.set_phase(phase().into());
    fx.set_loop_a(frac(a));
    fx.set_loop_b(frac(b));
}

/// Czy przycisk efektów świeci: inny preset niż zwykły, scena albo pętla w toku.
pub fn active() -> bool {
    preset_of(NOW.get()) != "normal" || !SCENE.get().is_empty() || phase() != "off"
}

fn apply_scene(name: &str) {
    let i = SCENES.iter().position(|s| *s == name).unwrap_or(0);
    SCENE.set(SCENES[i]);
    na::zaudio_cmd(Cmd::Scene { kind: i as u8 });
}

/// Ta sama scena drugi raz ją wyłącza.
fn set_scene(w: &AppWindow, name: &str) {
    apply_scene(if name == SCENE.get() { "" } else { name });
    keep();
    show(w);
    crate::player::poke();
}

fn set(w: &AppWindow, v: [f64; 3]) {
    NOW.set(v);
    apply(v);
    keep();
    show(w);
    crate::player::poke();
}

fn nearest(rate: f64) -> f64 {
    SPEEDS.into_iter().min_by(|a, b| (a - rate).abs().total_cmp(&(b - rate).abs())).unwrap_or(1.0)
}

/// Prędkość spoza panelu trafia na najbliższy jego stopień, żeby suwak pokazywał to, co słychać.
pub fn set_rate(w: &AppWindow, rate: f64) {
    if rate.is_finite() && rate > 0.0 {
        let mut v = NOW.get();
        v[0] = nearest(rate);
        set(w, v);
    }
}

/// A, potem B (wcześniejszy zamienia się z A, tuż przy A się nie liczy), potem koniec pętli.
pub fn cycle(ab: (Option<f64>, Option<f64>), t: f64) -> (Option<f64>, Option<f64>) {
    match ab {
        (Some(_), Some(_)) => (None, None),
        (None, _) => (Some(t), None),
        (Some(a), None) if (t - a).abs() > AB_MIN => (Some(a.min(t)), Some(a.max(t))),
        same => same,
    }
}

fn send_loop() {
    let (a, b) = AB.get();
    let on = a.is_some() && b.is_some();
    na::zaudio_cmd(Cmd::Loop {
        a: a.filter(|_| on),
        b: b.filter(|_| on),
    });
}

/// Nowy utwór kasuje pętlę.
pub fn track_changed() {
    crate::practice::track_changed();
    if AB.get() == (None, None) {
        return;
    }
    AB.set((None, None));
    send_loop();
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        show_loop(&w);
    }
}

/// Przycisk w pasku: otwiera albo zamyka okienko przy prawej krawędzi przycisku.
pub fn toggle(w: &AppWindow, anchor: [f32; 4]) {
    let fx = w.global::<Fx>();
    if fx.get_open() {
        return fx.set_open(false);
    }
    crate::menu::close(w);
    ANCHOR.set(anchor);
    fx.set_anchor_right(anchor[0] + anchor[2]);
    show(w);
    fx.set_open(true);
}

/// Wciśnięcie myszy poza okienkiem i jego przyciskiem zamyka okienko
pub fn press(w: &AppWindow, x: f32, y: f32) {
    if !w.global::<Fx>().get_open() {
        return;
    }
    let inside =
        |v: &[f32]| v.len() == 4 && x >= v[0] && x < v[0] + v[2] && y >= v[1] && y < v[1] + v[3];
    let panel: Vec<f32> = w.get_fx_box().iter().collect();
    if !inside(&panel) && !inside(&ANCHOR.get()) {
        w.global::<Fx>().set_open(false);
    }
}

pub fn install(w: &AppWindow, measuring: bool) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    crate::practice::install(w);
    NOW.set(read());
    episode_options(w);
    if !measuring {
        apply(NOW.get());
        apply_scene(&prefs::value(SCENE_KEY).unwrap_or_default());
    }
    show(w);
    let fx = w.global::<Fx>();
    let weak = w.as_weak();
    fx.on_pick_preset(move |name| {
        let Some(w) = weak.upgrade() else { return };
        if let Some((_, v)) = PRESETS.iter().find(|(n, _)| *n == name.as_str()) {
            if name == "normal" && !SCENE.get().is_empty() {
                set_scene(&w, "");
            }
            set(&w, *v);
        }
    });
    let weak = w.as_weak();
    fx.on_pick_scene(move |name| {
        if let Some(w) = weak.upgrade() {
            set_scene(&w, &name);
        }
    });
    let weak = w.as_weak();
    fx.on_step(move |kind, i| {
        let Some(w) = weak.upgrade() else { return };
        let k = match kind.as_str() {
            "speed" => 0,
            "pitch" => 1,
            _ => 2,
        };
        let mut v = NOW.get();
        v[k] = steps(k)[(i.max(0) as usize).min(steps(k).len() - 1)];
        set(&w, v);
    });
    let weak = w.as_weak();
    fx.on_own_toggle(move || {
        if let Some(w) = weak.upgrade() {
            toggle_own(&w);
        }
    });
    let weak = w.as_weak();
    fx.on_ab(move || {
        let Some(w) = weak.upgrade() else { return };
        AB.set(cycle(AB.get(), na::zaudio_snapshot().t));
        send_loop();
        show_loop(&w);
        crate::player::poke();
    });
    let weak = w.as_weak();
    fx.on_close(move || {
        if let Some(w) = weak.upgrade() {
            w.global::<Fx>().set_open(false);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_reads_back_only_effects_the_panel_can_show() {
        let saved = json!({ "a": [1.25, 4.0, 0.12, 1], "b": [9, -3, null, 77], "c": "x" });
        let all = saved.as_object().unwrap();
        assert_eq!(own_of(all, "a"), Some(([1.25, 4.0, 0.12], "8d")));
        assert_eq!(own_of(all, "b"), Some(([1.0, -3.0, 0.0], "")));
        assert_eq!((own_of(all, "c"), own_of(all, "d")), (None, None));
    }

    #[test]
    fn presets_and_loop_cycle_like_the_web() {
        assert_eq!(preset_of([0.85, -3.0, 0.35]), "slowed");
        assert_eq!(preset_of([0.85, 0.0, 0.0]), "custom");
        // wartość spoza suwaka zniknęłaby przy następnym starcie
        for (name, v) in PRESETS {
            assert!((0..3).all(|i| steps(i).contains(&v[i])), "{name}");
        }
        assert_eq!([1.0, 1.1, 0.5, 3.0].map(nearest), [1.0, 1.15, 0.75, 2.0]);
        let a = cycle((None, None), 10.0);
        assert_eq!(a, (Some(10.0), None));
        // B tuż przy A się nie liczy, wcześniejszy B zamienia się z A
        assert_eq!(cycle(a, 10.1), a);
        assert_eq!(cycle(a, 4.0), (Some(4.0), Some(10.0)));
        assert_eq!(cycle((Some(4.0), Some(10.0)), 7.0), (None, None));
    }
}
