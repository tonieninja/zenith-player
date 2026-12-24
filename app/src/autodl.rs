//! Ulubione i miks offline same trafiają na dysk: minutę po starcie, potem co godzinę.
use crate::downloads::{self, GIVE_UP};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;
use zenith_player_lib::{self as zp, filters::Keep, prefs};

pub const LIKED: &str = "zenith_dl_liked";
pub const SIZE: &str = "zenith_dl_mix";
pub const MIXED_AT: &str = "zenith_dl_mix_at";
const MARKS: &str = "zenith_dl_auto";
// [{id, title, type, ids}]; `ids` z ostatniego udanego wczytania, bo bez sieci lista nie może wyglądać na pustą
const LISTS: &str = "zenith_dl_lists";
// starsze ulubione zajęłyby dziesiątki GB, gdyby ktoś włączył to bez limitu miejsca
const LIKED_MAX: usize = 500;
const DAY_MS: i64 = 86_400_000;
const FIRST: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

/// liked, mix, list: pobrane samo; drop: do skasowania, gdy przestanie grać; skip: usunięte ręcznie, nie wraca.
pub type Marks = BTreeMap<String, String>;

pub fn marks() -> Marks {
    prefs::value(MARKS).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

pub fn change(f: impl FnOnce(&mut Marks)) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let before = marks();
    let mut m = before.clone();
    f(&mut m);
    if m != before {
        prefs::put(MARKS, &serde_json::to_string(&m).unwrap_or_default());
    }
}

/// Utwór zdjęty z ulubionych: jego plik znika, jeśli pobrał się sam.
pub fn unliked(ids: &[String]) {
    // lista z konta jest z doby, więc bez tego zdjęte serce wróciłoby jako polubione
    ACCOUNT.with_borrow_mut(|a| a.1.retain(|t| !ids.contains(&id_of(t))));
    change(|m| {
        for id in ids {
            if let Some(mark) = m.get_mut(id).filter(|v| *v == "liked") {
                *mark = "drop".into();
            }
        }
    });
}

fn lists() -> Vec<Value> {
    prefs::value(LISTS).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

fn put_lists(l: &[Value]) {
    match l.is_empty() {
        true => prefs::clear(LISTS),
        false => prefs::put(LISTS, &Value::from(l.to_vec()).to_string()),
    }
}

pub fn keeps(id: &str) -> bool {
    lists().iter().any(|l| l["id"] == id)
}

/// „Trzymaj w pobranych”: wyłączenie zostawia pliki, tylko przestaje o nie dbać.
pub fn keep_list(card: &Value) {
    let id = card["id"].as_str().unwrap_or("");
    let mut all = lists();
    let name = card["title"].as_str().unwrap_or("");
    let tell = |key: &str| {
        let text = zp::i18n::current().get(key).replace("{name}", name);
        crate::toast::push(&text, crate::toast::Tone::Success);
    };
    if let Some(i) = all.iter().position(|l| l["id"] == id) {
        let gone = ids_of(&all.remove(i));
        let rest: HashSet<String> = all.iter().flat_map(ids_of).collect();
        change(|m| m.retain(|k, v| v != "list" || rest.contains(k) || !gone.contains(k)));
        put_lists(&all);
        return tell("dlKeepOff");
    }
    all.push(json!({ "id": id, "title": name, "type": card["type"], "ids": [] }));
    put_lists(&all);
    crate::settings::set_plugin_on("offline-downloads", true);
    tell("dlKeepOn");
    READY.set(true);
    soon();
}

fn ids_of(list: &Value) -> Vec<String> {
    let ids = list["ids"].as_array().into_iter().flatten();
    ids.filter_map(|x| x.as_str().map(str::to_string)).collect()
}

thread_local! {
    static READY: Cell<bool> = const { Cell::new(false) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static HOURLY: slint::Timer = slint::Timer::default();
    static SOON: slint::Timer = slint::Timer::default();
    // polubione z konta: którego i kiedy wczytane
    static ACCOUNT: RefCell<(i64, Vec<Value>)> = const { RefCell::new((0, Vec::new())) };
}

pub fn start() {
    use slint::TimerMode::{Repeated, SingleShot};
    HOURLY.with(|t| {
        t.start(SingleShot, FIRST, || {
            READY.set(true);
            run();
            HOURLY.with(|t| t.start(Repeated, HOUR, run));
        });
    });
}

/// Zmiana ustawień i nowe serduszko działają po chwili, ale nie podczas startu aplikacji.
pub fn soon() {
    if READY.get() {
        SOON.with(|t| t.start(slint::TimerMode::SingleShot, Duration::from_secs(3), run));
    }
}

/// Inne konto ma inne polubione.
pub fn account_changed() {
    ACCOUNT.take();
    soon();
}

/// Czy cokolwiek pobiera się samo.
pub fn on() -> bool {
    liked_on() || mix_size() > 0 || !lists().is_empty()
}

/// Po skasowaniu wszystkich pobranych nic nie może wrócić samo.
pub fn off() {
    prefs::put(LIKED, "0");
    prefs::put(SIZE, "0");
    put_lists(&[]);
    change(|m| m.clear());
}

fn liked_on() -> bool {
    prefs::value(LIKED).as_deref() == Some("1")
}

fn mix_size() -> usize {
    prefs::value(SIZE).and_then(|v| v.parse().ok()).filter(|n| [25, 50, 100].contains(n)).unwrap_or(0)
}

fn id_of(t: &Value) -> String {
    t["id"].as_str().unwrap_or("").to_string()
}

fn run() {
    let idle = !on() && marks().values().all(|v| v == "skip" || v == "liked");
    if idle || BUSY.replace(true) {
        return;
    }
    let _ = slint::spawn_local(async {
        let now = || (liked_on(), mix_size(), lists().len());
        let before = now();
        sync(before.0, before.1).await;
        BUSY.set(false);
        if before != now() {
            soon();
        }
    });
}

/// Zapisane na tym komputerze i polubione na koncie, bez powtórek; konto pytane raz na dobę.
pub(crate) async fn favorites() -> Vec<Value> {
    let now = zp::now_ms();
    let stale = ACCOUNT.with_borrow(|a| a.1.is_empty() || now - a.0 > DAY_MS);
    if stale && crate::account::signed_in() {
        let got = zp::rt::spawn(zp::innertube::account_likes_native()).await;
        if let Ok(Ok(list)) = got {
            ACCOUNT.set((now, list.as_array().cloned().unwrap_or_default()));
        }
    }
    ACCOUNT.with_borrow(|a| crate::library::merge_favorites(&crate::favorites::list(), &a.1))
}

async fn sync(liked_on: bool, size: usize) {
    let playing = id_of(&zp::native_audio::headless::current_track());
    let keep = Keep::now();
    let mut liked = if liked_on { favorites().await } else { Vec::new() };
    liked.retain(|t| keep.track(t, None));
    liked.truncate(LIKED_MAX);
    let ids: Vec<String> = liked.iter().map(id_of).collect();
    let now = playing.clone();
    let first = zp::rt::spawn_blocking(move || {
        let mut have: HashSet<String> = zp::downloads_list().into_iter().map(|d| d.id).collect();
        change(|m| settle(m, &ids, size));
        sweep(&mut have, &now);
        have
    });
    let Ok(mut have) = first.await else { return };
    if !can_download().await {
        return;
    }
    if liked_on {
        fetch("liked", liked, &mut have, self::liked_on).await;
    }
    let kept = kept_tracks().await;
    let fresh: HashSet<String> = lists().iter().flat_map(ids_of).collect();
    let now = playing.clone();
    let swept = zp::rt::spawn_blocking(move || {
        change(|m| {
            retire(m, "list", &fresh);
            for (_, mark) in m.iter_mut().filter(|(id, v)| fresh.contains(*id) && (*v == "mix" || *v == "drop")) {
                *mark = "list".into();
            }
        });
        sweep(&mut have, &now);
        have
    });
    let Ok(mut have) = swept.await else { return };
    let kept = kept.into_iter().filter(|t| keep.track(t, None)).collect();
    fetch("list", kept, &mut have, || !lists().is_empty()).await;
    let mixed: i64 = prefs::value(MIXED_AT).and_then(|v| v.parse().ok()).unwrap_or(0);
    if size == 0 || zp::now_ms() - mixed < DAY_MS || mix_size() != size {
        return;
    }
    let mut mix = zp::rt::spawn(crate::recs::offline_mix(size * 2)).await.unwrap_or_default();
    mix.retain(|t| keep.track(t, None));
    mix.truncate(size);
    if mix.is_empty() {
        return;
    }
    let fresh: HashSet<String> = mix.iter().map(id_of).collect();
    let swept = zp::rt::spawn_blocking(move || {
        change(|m| retire(m, "mix", &fresh));
        sweep(&mut have, &playing);
        have
    });
    let Ok(mut have) = swept.await else { return };
    let saved = fetch("mix", mix, &mut have, || mix_size() == size).await;
    // nic nowego albo cokolwiek pobrane to miks na dziś; sama porażka spróbuje znowu za godzinę
    if saved != Some(0) && mix_size() == size {
        prefs::put(MIXED_AT, &zp::now_ms().to_string());
    }
}

/// Utwory trzymanych list; nieudane wczytanie zostawia zapamiętane id, więc nic nie znika bez sieci.
async fn kept_tracks() -> Vec<Value> {
    let mut out = Vec::new();
    for list in lists() {
        let Some(id) = list["id"].as_str().map(str::to_string) else { continue };
        let card = json!({ "id": id, "type": list["type"], "title": list["title"], "artist": "", "cover": "" });
        let got = match id.starts_with("lib:") {
            true => crate::library::tracks_of(&id).await,
            false => zp::rt::spawn(crate::recs::collection(card, |_| {})).await.ok().and_then(Result::ok).and_then(|v| {
                // kopia sprzed utraty sieci jest starsza niż zapamiętane id
                (v["copy"] != true && v["cut"] != true).then(|| v["items"].as_array().cloned())?
            }),
        };
        let Some(tracks) = got else { continue };
        let ids: Vec<String> = tracks.iter().map(id_of).filter(|i| crate::playerview::video_id(i)).collect();
        let mut all = lists();
        if let Some(l) = all.iter_mut().find(|l| l["id"] == id.as_str()) {
            l["ids"] = json!(ids);
            put_lists(&all);
        }
        out.extend(tracks);
    }
    out
}

/// Ulubiony plik nie może zniknąć z miksem ani przez serduszko zdjęte i oddane w tej samej chwili.
fn settle(m: &mut Marks, liked: &[String], size: usize) {
    if size == 0 {
        retire(m, "mix", &HashSet::new());
    }
    for id in liked {
        if let Some(mark) = m.get_mut(id).filter(|v| *v == "mix" || *v == "drop") {
            *mark = "liked".into();
        }
    }
}

/// Pliki z tym znakiem spoza nowej listy są do skasowania.
fn retire(m: &mut Marks, kind: &str, fresh: &HashSet<String>) {
    for (id, mark) in m.iter_mut() {
        if mark == kind && !fresh.contains(id) {
            *mark = "drop".into();
        }
    }
}

/// Kasuje pliki ze znakiem drop i zapomina znaki po pobraniach, które się nie udały.
fn sweep(have: &mut HashSet<String>, playing: &str) {
    for (id, mark) in marks() {
        if mark == "skip" || (mark != "drop" && have.contains(&id)) || id == playing {
            continue;
        }
        // plik jeszcze otwarty: następne przejście spróbuje znowu
        if have.contains(&id) && zp::downloads_delete(id.clone()).is_err() {
            continue;
        }
        have.remove(&id);
        change(|m| {
            if m.get(&id) == Some(&mark) {
                m.remove(&id);
            }
        });
    }
}

async fn can_download() -> bool {
    !crate::net::offline() && zp::rt::spawn_blocking(zp::network_metered).await.ok().flatten() != Some(true)
}

/// Pobiera po jednym i bez komunikatów; `None`, gdy nie było czego. `on` przerywa po wyłączeniu w połowie.
async fn fetch(mark: &str, tracks: Vec<Value>, have: &mut HashSet<String>, on: impl Fn() -> bool) -> Option<usize> {
    let known = marks();
    let skip = |id: &String| known.get(id).is_some_and(|m| m == "skip");
    let add: Vec<Value> = tracks
        .into_iter()
        .filter(|t| {
            let id = id_of(t);
            crate::playerview::video_id(&id) && !have.contains(&id) && !skip(&id)
        })
        .collect();
    if add.is_empty() {
        return None;
    }
    // znak przed pobraniem: po zamknięciu aplikacji w połowie plik nadal wiadomo czyj
    change(|m| m.extend(add.iter().map(|t| (id_of(t), mark.to_string()))));
    let (mut saved, mut in_row) = (0, 0);
    for t in add {
        // „Pobierz całość” użytkownika ma pierwszeństwo
        while downloads::running() {
            let _ = zp::rt::spawn(tokio::time::sleep(Duration::from_secs(5))).await;
        }
        if !on() || !can_download().await {
            break;
        }
        let Some(job) = downloads::request(&t) else { continue };
        match zp::rt::spawn(job).await.map_err(|e| e.to_string()).and_then(|r| r) {
            Ok(_) => {
                (saved, in_row) = (saved + 1, 0);
                have.insert(id_of(&t));
            }
            Err(e) if e.contains("cancelled") || e.contains("already downloading") => {}
            Err(e) => {
                in_row += 1;
                if in_row >= GIVE_UP || e.contains("downloads limit") {
                    zp::diag::warn(format!("[app] automatic downloads stopped: {e}"));
                    break;
                }
            }
        }
    }
    Some(saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(list: &[(&str, &str)]) -> Marks {
        list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn a_liked_file_outlives_the_mix_it_came_with() {
        let mut marks = m(&[("a", "mix"), ("b", "mix"), ("c", "drop"), ("d", "skip"), ("e", "liked")]);
        settle(&mut marks, &["a".into(), "c".into(), "d".into()], 0);
        assert_eq!(marks, m(&[("a", "liked"), ("b", "drop"), ("c", "liked"), ("d", "skip"), ("e", "liked")]));
    }

    #[test]
    fn a_new_mix_retires_only_the_old_mix() {
        let mut marks = m(&[("a", "mix"), ("b", "mix"), ("c", "liked"), ("d", "skip"), ("e", "list")]);
        retire(&mut marks, "mix", &HashSet::from(["b".to_string()]));
        assert_eq!(marks, m(&[("a", "drop"), ("b", "mix"), ("c", "liked"), ("d", "skip"), ("e", "list")]));
    }
}
