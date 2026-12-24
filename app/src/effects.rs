// Tempo, tonacja, pogłos i pętla A-B.
use crate::ui::{AppWindow, Fx};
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
    let mut out = PRESETS[0].1;
    for (i, key) in keys().iter().enumerate() {
        let v = prefs::value(key).and_then(|s| s.parse::<f64>().ok());
        if let Some(v) = v.filter(|v| steps(i).iter().any(|x| (x - v).abs() < 1e-9)) {
            out[i] = v;
        }
    }
    out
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

/// Nowy utwór: odcinek i piosenka mają osobną prędkość i osobne przycinanie ciszy.
pub fn episode(w: &AppWindow, on: bool) {
    if EPISODE.replace(on) == on {
        return;
    }
    let mut v = NOW.get();
    v[0] = read()[0];
    if v[0] != NOW.get()[0] {
        NOW.set(v);
        na::zaudio_cmd(Cmd::Rate { r: v[0] });
    }
    episode_options(w);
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
    na::zaudio_cmd(Cmd::SkipSilence {
        on: trims_episode() || crate::sound::flag("zenith_skip_silence", false),
    });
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
    prefs::put_later(SCENE_KEY, SCENE.get());
    show(w);
    crate::player::poke();
}

fn set(w: &AppWindow, v: [f64; 3]) {
    NOW.set(v);
    apply(v);
    for (k, x) in keys().into_iter().zip(v) {
        prefs::put_later(k, x.to_string());
    }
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
