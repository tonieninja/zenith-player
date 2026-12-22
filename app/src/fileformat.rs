//! Znaczek „FLAC 24/96” przy tytule: format z pliku na dysku i ostrzeżenie, gdy widmo urywa się jak po kodeku stratnym.
use crate::ui::{AppWindow, Now};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::collections::HashMap;
use zenith_player_lib as zp;
use zp::native_audio as na;

type Format = Option<(&'static str, u32, u32)>;

/// Co mówi sam plik: nazwa formatu (brak przy stratnym w płycie z CUE) i pasmo, na którym kończy się dźwięk.
#[derive(Clone, Copy)]
struct Told {
    name: Option<&'static str>,
    cut: Option<u32>,
}

thread_local! {
    static SHOWN: RefCell<(Format, String)> = const { RefCell::new((None, String::new())) };
    static TOLD: RefCell<HashMap<String, Option<Told>>> = RefCell::new(HashMap::new());
}

fn ask(id: &str) -> Option<Told> {
    let path = zp::pcm_file::of(id)?;
    let name = zp::pcm_file::name(&path);
    let own = !zp::pcm_file::wanted(&path);
    // ALAC i inne formaty czyta sam silnik i zna ich nazwę
    Some(Told { name: if own { Some("") } else { name }, cut: na::cutoff::find(&path) })
}

fn show(w: &AppWindow, format: Format, told: Option<Told>) {
    let lang = zp::innertube::native_lang();
    let named = match (format, told) {
        (_, Some(Told { name: None, .. })) => None,
        (Some((_, rate, bits)), Some(Told { name: Some(n), .. })) if !n.is_empty() => Some((n, rate, bits)),
        _ => format,
    };
    let mut text = crate::playerview::format_badge(named, &lang);
    let mut tip = String::new();
    if let Some(hz) = told.and_then(|t| t.cut).filter(|_| !text.is_empty()) {
        let khz = (f64::from(hz) / 1000.0).round().to_string();
        text = format!("{text} · {khz} kHz");
        tip = zp::i18n::current().get("losslessCut").replace("{khz}", &khz);
    }
    let now = w.global::<Now>();
    now.set_format(text.into());
    now.set_format_tip(tip.into());
}

/// Wołane przy każdym odświeżeniu paska; pracuje dopiero przy zmianie utworu albo formatu.
pub fn on_tick(w: &AppWindow, id: &str) {
    let format = na::playing_format();
    if SHOWN.with_borrow(|s| s.0 == format && s.1 == id) {
        return;
    }
    SHOWN.set((format, id.to_string()));
    let known = TOLD.with_borrow(|t| t.get(id).copied());
    show(w, format, known.flatten());
    if known.is_some() || format.is_none_or(|f| f.2 == 0) {
        return;
    }
    let (weak, id) = (w.as_weak(), id.to_string());
    let _ = slint::spawn_local(async move {
        let asked = id.clone();
        let told = zp::rt::spawn_blocking(move || ask(&asked)).await.ok().flatten();
        TOLD.with_borrow_mut(|t| {
            if t.len() > 500 {
                t.clear();
            }
            t.insert(id.clone(), told);
        });
        let (format, now) = SHOWN.with_borrow(|s| s.clone());
        if let Some(w) = weak.upgrade().filter(|_| now == id) {
            show(&w, format, told);
        }
    });
}
