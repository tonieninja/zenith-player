// Zapamiętana kolejność każdej listy i widok siatki Biblioteki, wspólne dla Biblioteki i stron list.
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use zenith_player_lib::prefs;

const KEY: &str = "zenith_list_orders";

fn no(v: &bool) -> bool {
    !*v
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Saved {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub by: String,
    #[serde(skip_serializing_if = "no")]
    pub desc: bool,
    #[serde(skip_serializing_if = "no")]
    pub grid: bool,
}

type All = BTreeMap<String, Saved>;

thread_local! {
    // zapis idzie w tle, więc odczyt zaraz po nim bierze stan stąd, nie z bazy
    static ALL: RefCell<Option<All>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut All) -> R) -> R {
    ALL.with(|a| {
        let read = || prefs::value(KEY).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        f(a.borrow_mut().get_or_insert_with(read))
    })
}

pub fn get(list: &str) -> Saved {
    with(|all| all.get(list).cloned().unwrap_or_default())
}

/// Lista w zwykłej kolejności nie zostawia wpisu, więc zapis rośnie tylko o te ustawione inaczej.
fn set(all: &mut All, list: &str, v: Saved) {
    if v == Saved::default() {
        all.remove(list);
    } else {
        all.insert(list.to_string(), v);
    }
}

pub fn put(list: &str, mut v: Saved) {
    if v.by == "order" {
        v.by.clear();
    }
    let text = with(|all| {
        set(all, list, v);
        serde_json::to_string(all).unwrap_or_default()
    });
    prefs::put_later(KEY, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changed_lists_are_kept_and_old_text_still_reads() {
        let mut all: All = serde_json::from_str(r#"{"a":{"by":"title","desc":true},"b":{"grid":true}}"#).unwrap();
        assert_eq!(all["a"], Saved { by: "title".into(), desc: true, grid: false });
        set(&mut all, "a", Saved::default());
        set(&mut all, "c", Saved { desc: true, ..Saved::default() });
        assert_eq!(serde_json::to_string(&all).unwrap(), r#"{"b":{"grid":true},"c":{"desc":true}}"#);
    }
}
