// Utwór, na którym skończyła się każda lista; strona długiej listy ma dzięki temu „Od utworu N”.
use std::cell::RefCell;
use zenith_player_lib::{i18n, native_audio::headless, prefs};

const KEY: &str = "zenith_list_places";
const MAX: usize = 200;
// na krótkiej liście miejsce widać bez przycisku
const LONG: usize = 15;

type Places = Vec<(String, String)>;

thread_local! {
    static ALL: RefCell<Option<Places>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Places) -> R) -> R {
    ALL.with(|a| {
        let read = || prefs::value(KEY).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        f(a.borrow_mut().get_or_insert_with(read))
    })
}

fn get(list: &str) -> Option<String> {
    with(|all| all.iter().find(|(l, _)| l == list).map(|(_, t)| t.clone()))
}

/// Ostatnio grana lista stoi na końcu, a najdawniejsza wypada.
fn set(all: &mut Places, list: &str, track: &str) {
    all.retain(|(l, _)| l != list);
    all.push((list.into(), track.into()));
    let old = all.len().saturating_sub(MAX);
    all.drain(..old);
}

/// Klucz granej listy: id strony, a przy liście z tego komputera jej nazwa.
fn playing() -> Option<String> {
    let text = |k| headless::plan_value(k).as_str().filter(|v| !v.is_empty()).map(str::to_string);
    text("playingFromId").or_else(|| text("playingFrom"))
}

/// Wiersz, na którym skończyła się lista; None przy krótkiej, zaczętej od nowa, dogranej do końca i grającej.
pub fn place(list: &str, len: usize, find: impl FnOnce(&str) -> Option<usize>) -> Option<usize> {
    if len < LONG || playing().as_deref() == Some(list) {
        return None;
    }
    find(&get(list)?).filter(|at| (1..len - 1).contains(at))
}

/// Napis przycisku; pusty go chowa.
pub fn label(at: Option<usize>) -> slint::SharedString {
    at.map(|at| i18n::current().get("resumeAt").replace("{n}", &(at + 1).to_string())).unwrap_or_default().into()
}

/// Nowy utwór w kolejce; losowa kolejność nie ma miejsca, do którego warto wracać.
pub fn note(track: &str) {
    let Some(list) = playing().filter(|_| !track.is_empty()) else { return };
    if headless::plan_value("shuffle") == true || get(&list).as_deref() == Some(track) {
        return;
    }
    let text = with(|all| {
        set(all, &list, track);
        serde_json::to_string(all).unwrap_or_default()
    });
    prefs::put_later(KEY, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_keeps_its_last_song_and_the_oldest_list_falls_out() {
        let mut all = Places::new();
        for i in 0..=MAX {
            set(&mut all, &i.to_string(), "a");
        }
        set(&mut all, "1", "b");
        assert_eq!((all.len(), all[0].0.as_str()), (MAX, "2"));
        assert_eq!(all.last(), Some(&("1".to_string(), "b".to_string())));
    }
}
