//! Dwa przypięte wyjścia przełączane skrótem i nazwa tego, na którym silnik naprawdę gra.
use super::{exclusive, output};
use crate::prefs;
use std::sync::Mutex;

pub const PINS: &str = "zenith_output_pins";
const OUTPUT: &str = "zenith_audio_output";

static PLAYING_ON: Mutex<String> = Mutex::new(String::new());

/// Woła wątek wyjścia po otwarciu urządzenia; okno dobiera do niego korektor.
pub(super) fn opened(name: Option<&str>) {
    let Some(name) = name else { return };
    let mut on = PLAYING_ON.lock().unwrap_or_else(|p| p.into_inner());
    if *on != name {
        *on = name.to_string();
        drop(on);
        crate::host::emit("zaudio-device", name);
    }
}

/// Wyjście, na którym gra silnik, a przed pierwszym dźwiękiem to, na którym zagra; pytanie systemu trwa.
pub fn output_name() -> String {
    let on = PLAYING_ON.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if on.is_empty() {
        output::next_output().unwrap_or_default()
    } else {
        on
    }
}

/// Do karty idą te same próbki co w pliku, dopóki nie włączy się żaden efekt.
pub fn bit_perfect() -> bool {
    exclusive::active() && !output::colored()
}

/// Przypięte wyjścia; pusty napis to domyślne systemu, a na drugim miejscu brak wyboru.
pub fn pins() -> [String; 2] {
    prefs::value(PINS)
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn set_pin(i: usize, name: &str) {
    let mut p = pins();
    p[i] = name.to_string();
    match serde_json::to_string(&p) {
        Ok(s) if p.iter().any(|n| !n.is_empty()) => prefs::put(PINS, &s),
        _ => prefs::clear(PINS),
    }
}

/// Drugie z pary; gdy gra coś spoza niej, pierwsze.
fn other<'a>(pins: &'a [String; 2], cur: &str) -> &'a str {
    &pins[usize::from(pins[0] == cur)]
}

/// Skrót „przełącz wyjście”; lista urządzeń trwa, więc obok wątku, który złapał klawisz.
pub fn swap_output() {
    std::thread::spawn(|| {
        let pins = pins();
        let cur = prefs::value(OUTPUT).unwrap_or_default();
        let next = other(&pins, &cur).to_string();
        let list = output::devices();
        let reason = match () {
            () if pins[0] == pins[1] || pins[1].is_empty() => Some("pins"),
            () if !next.is_empty() && !list.iter().any(|(id, _)| *id == next) => Some("missing"),
            () => None,
        };
        if reason.is_none() {
            if next.is_empty() {
                prefs::clear(OUTPUT);
            } else {
                prefs::put(OUTPUT, &next);
            }
            output::set_preferred(Some(next.clone()));
        }
        let name = list.into_iter().find(|(id, _)| *id == next).map(|d| d.1);
        let name = name.unwrap_or(next);
        crate::host::emit(
            "zaudio-swapped",
            serde_json::json!({ "name": name, "reason": reason }),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shortcut_goes_back_and_forth_and_starts_from_the_first() {
        let pins = ["".to_string(), "Buds".to_string()];
        assert_eq!(other(&pins, ""), "Buds");
        assert_eq!(other(&pins, "Buds"), "");
        assert_eq!(other(&pins, "TV"), "");
    }
}
