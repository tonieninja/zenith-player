// Przełączniki strojenia radia (useRadio.ts i RadioChips.tsx) nad kolejką i listą „Następne”.
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Radio};
use serde_json::{json, Value};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::{Cell, RefCell};
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp, innertube};

thread_local! {
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static CHIPS: RefCell<Vec<Value>> = RefCell::default();
    // licznik odrzuca odpowiedź, która przyszła po zmianie kolejki
    static GEN: Cell<u64> = const { Cell::new(0) };
    // wybrane strojenie: z niego silnik dociąga też radio na końcu kolejki
    static TUNE: RefCell<Value> = const { RefCell::new(Value::Null) };
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    w.global::<Radio>().on_tune(|i| with_window(|w| tune(w, i)));
}

pub fn tuned() -> Value {
    TUNE.with(|t| t.borrow().clone())
}

/// Nowa kolejka: przełączniki należą do poprzedniej.
pub fn reset() {
    GEN.set(GEN.get() + 1);
    set_tune(Value::Null);
    if CHIPS.with(|c| std::mem::take(&mut *c.borrow_mut())).is_empty() {
        return;
    }
    with_window(|w| w.global::<Radio>().set_chips(ModelRc::default()));
}

fn set_tune(tune: Value) {
    let mut radio = headless::plan_value("radio");
    if radio.is_object() && radio["tune"] != tune {
        radio["tune"] = tune.clone();
        headless::set_plan_value("radio", radio);
    }
    TUNE.with(|t| *t.borrow_mut() = tune);
}

/// loadRadioChips: przełączniki radia od utworu (`playlist` pusty) albo miksu, po starcie jego kolejki.
pub fn load(video: &str, playlist: Option<&str>) {
    let gen = GEN.get();
    let list = playlist.map_or_else(|| format!("RDAMVM{video}"), str::to_string);
    let task = zp::rt::spawn(innertube::radio_chips_native(video.to_string(), list));
    let _ = slint::spawn_local(async move {
        let Ok(Ok(Value::Array(chips))) = task.await else { return };
        if chips.is_empty() || gen != GEN.get() {
            return;
        }
        let active = chips.iter().position(|c| c["selected"] == true).unwrap_or(0);
        let names: Vec<slint::SharedString> = chips.iter().map(|c| c["label"].as_str().unwrap_or("").into()).collect();
        CHIPS.with(|c| *c.borrow_mut() = chips);
        with_window(|w| {
            let r = w.global::<Radio>();
            r.set_active(active as i32);
            r.set_busy(-1);
            r.set_chips(ModelRc::new(VecModel::from(names)));
        });
    });
}

/// tuneRadio: zagrane, grany i dołożone zostają, a reszta kolejki idzie z dostrojonego radia.
fn tune(w: &AppWindow, i: i32) {
    let r = w.global::<Radio>();
    let cur = headless::current_track()["id"].as_str().unwrap_or("").to_string();
    let chip = CHIPS.with(|c| c.borrow().get(i.max(0) as usize).cloned());
    let Some(chip) = chip.filter(|_| !cur.is_empty() && r.get_busy() < 0 && i != r.get_active()) else { return };
    let gen = GEN.get();
    r.set_busy(i);
    let text = |k: &str| chip[k].as_str().unwrap_or("").to_string();
    let to = (text("playlistId"), text("params"));
    let tune = json!({ "playlistId": to.0, "params": to.1 });
    let task = zp::rt::spawn(innertube::radio_native(cur, false, Some(to)));
    let _ = slint::spawn_local(async move {
        let list = match task.await {
            Ok(Ok(Value::Array(list))) => list,
            _ => Vec::new(),
        };
        if gen != GEN.get() {
            return;
        }
        let ok = !list.is_empty() && crate::queue::replace_upcoming(list);
        if ok {
            crate::play::drop_tail();
            set_tune(tune);
        } else {
            toast::push(zp::i18n::current().get("radioTuneFailed"), Tone::Error);
        }
        with_window(|w| {
            let r = w.global::<Radio>();
            r.set_busy(-1);
            if ok {
                r.set_active(i);
            }
        });
    });
}
