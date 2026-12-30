use crate::notifications::toast::{self, Tone};
use crate::ui::{AppWindow, Nav};
use serde_json::{json, Value};
use slint::ComponentHandle;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zenith_player_lib::i18n::Texts;
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp, innertube};

static SEQ: AtomicU64 = AtomicU64::new(0);
const ORDER: &str = "unshuffled";

thread_local! {
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static CARDS: RefCell<HashMap<String, Value>> = RefCell::default();
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

pub fn open_from() {
    let (id, title) = (headless::plan_value("playingFromId"), headless::plan_value("playingFrom"));
    let Some(id) = id.as_str().filter(|id| !id.is_empty()) else { return };
    if !has_page(id) {
        return with_window(crate::player::now_playing::open);
    }
    let kind = if id.starts_with("UC") {
        "artist"
    } else if ["MPRE", "OLAK5uy", "spotify:album:"].iter().any(|p| id.starts_with(p)) {
        "album"
    } else {
        "playlist"
    };
    let card = json!({ "id": id, "type": kind, "title": title, "artist": "", "cover": "" });
    with_window(|w| crate::library::open_pin(w, &card));
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
}

pub fn open_page(entry: String, card: Option<Value>) {
    if let Some(c) = card {
        remember(entry.clone(), c);
    }
    with_window(|w| w.global::<Nav>().invoke_go(entry.into()));
}

fn remember(entry: String, card: Value) {
    CARDS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 300 {
            m.clear();
        }
        m.insert(entry, card);
    });
}

pub fn card(entry: &str) -> Option<Value> {
    CARDS.with(|m| m.borrow().get(entry).cloned())
}

fn plain(id: &str) -> &str {
    id.strip_prefix("VL").unwrap_or(id)
}

fn has_page(id: &str) -> bool {
    let p = plain(id);
    !p.starts_with("RD") || p.starts_with("RDCLAK") || p.starts_with("RDTMAK") || p == "RDPN"
}

fn is_video(id: &str) -> bool {
    id.len() == 11
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn own_page(id: &str) -> bool {
    id.starts_with(zp::media_server::PAGE) || id.starts_with(zp::LOCAL_PAGE)
}

pub fn item<'a>(t: &Value, list: impl Into<Cow<'a, [Value]>>, title: &str, play: bool) {
    let kind = t["type"].as_str().unwrap_or("");
    let id = t["id"].as_str().unwrap_or("");
    match kind {
        "artist" if own_page(id) && play => collection(t.clone(), false),
        "artist" if own_page(id) => open_page(format!("collection:{id}"), Some(t.clone())),
        "artist" | "profile" => open_page(format!("browse:{id}"), Some(t.clone())),
        "album" | "playlist" | "podcast" if play || !has_page(id) => collection(t.clone(), false),
        "album" | "playlist" | "podcast" => open_page(format!("collection:{id}"), Some(t.clone())),
        _ if kind == "track" || is_video(id) => tracks(t, list, Some(title)),
        _ => collection(t.clone(), false),
    }
}

pub fn hero_label(t: &Value) -> String {
    let opens = matches!(t["type"].as_str(), Some("artist" | "profile")) && !own_page(t["id"].as_str().unwrap_or(""));
    tr(if opens { "ctxGoToArtist" } else { "play" })
}

const DOUBLE: Duration = Duration::from_millis(500);

pub fn row<'a>(t: &Value, list: impl Into<Cow<'a, [Value]>>, title: &str, play: bool) {
    row_of(t, list, title, play, None, 0);
}

pub fn first_click(id: &str) -> bool {
    thread_local! {
        static LAST: RefCell<Option<(String, Instant)>> = const { RefCell::new(None) };
    }
    let mut keys = false;
    with_window(|w| keys = w.global::<crate::ui::Rows>().get_on());
    if keys || !crate::settings::plugin_options::flag("zenith_double_click", false) {
        return false;
    }
    let now = Instant::now();
    let first = LAST.take().filter(|(was, at)| was == id && now - *at < DOUBLE).is_none();
    if first {
        LAST.set(Some((id.to_string(), now)));
    }
    first
}

pub fn row_of<'a>(t: &Value, list: impl Into<Cow<'a, [Value]>>, title: &str, play: bool, page: Option<&str>, at: usize) {
    if !play && t["type"] == "track" && first_click(t["id"].as_str().unwrap_or("")) {
        return;
    }
    match page {
        Some(p) if t["type"] == "track" => tracks_of(t, list, Some(title), Some(p), at),
        _ => item(t, list, title, play),
    }
}

pub fn shuffled(list: Vec<Value>, title: &str, page: Option<&str>) {
    SEQ.fetch_add(1, Ordering::Relaxed);
    let order = order_of(&list);
    start(smart_shuffle(list), 0, Some(title.to_string()), page, order);
}

pub fn tracks<'a>(t: &Value, list: impl Into<Cow<'a, [Value]>>, from: Option<&str>) {
    tracks_of(t, list, from, None, 0);
}

pub fn tracks_of<'a>(t: &Value, list: impl Into<Cow<'a, [Value]>>, from: Option<&str>, page: Option<&str>, at: usize) {
    SEQ.fetch_add(1, Ordering::Relaxed);
    let playable = |i: &Value| i["type"] == "track" || is_video(i["id"].as_str().unwrap_or(""));
    let list = list.into();
    let before = list.iter().take(at).filter(|i| playable(i)).count();
    let queue = match list {
        Cow::Owned(mut q) => {
            q.retain(playable);
            q
        }
        Cow::Borrowed(q) => q.iter().filter(|i| playable(i)).cloned().collect(),
    };
    let same = (0..queue.len()).filter(|&i| queue[i]["id"] == t["id"]);
    let (queue, at, from) = match same.min_by_key(|i| i.abs_diff(before)) {
        Some(at) => (queue, at, from),
        None => (vec![t.clone()], 0, None),
    };
    start(queue, at, from.map(str::to_string), page, Value::Null);
}

fn start(queue: Vec<Value>, at: usize, from: Option<String>, page: Option<&str>, order: Value) {
    crate::player::radio_tuning::reset();
    crate::views::recently_played::started(page, from.as_deref(), queue.get(at));
    let queue = headless::with_queue(|q, i| with_added(queue, at, q, i));
    headless::set_plan_value("playingFromId", page.map_or(Value::Null, |p| plain(p).into()));
    headless::play_queue(queue, at, from.as_deref());
    if !order.is_null() {
        headless::set_plan_value("shuffle", Value::from(true));
    }
    headless::set_plan_value(ORDER, order);
    crate::player::player_bar::poke();
    if crate::settings::plugin_options::flag("zenith_open_player", true) {
        with_window(crate::player::now_playing::open);
    }
}

fn with_added(mut queue: Vec<Value>, at: usize, old: &[Value], i: usize) -> Vec<Value> {
    let Some(now) = queue.get(at).map(|t| key(t).to_string()) else { return queue };
    let run = old.iter().skip(i + 1).take_while(|t| t["added"] == true);
    let kept: Vec<Value> = run.filter(|t| key(t) != now).cloned().collect();
    queue.splice(at + 1..at + 1, kept);
    queue
}

const FROM: [&str; 20] = [
    "quickPicks", "favs", "libLocal", "libLocalSection", "libHistory", "libSongs", "recapTopTracks", "suggestTitle", "pinned",
    "newEpisodes", "ownMixes", "mixDay", "mixRepeat", "mixForgotten", "mixYear", "mixesForYou", "forYouVideos",
    "forYouCommunity", "releasesFollowed", "artistRadio",
];

pub fn retitle(was: &Texts) {
    let from = headless::plan_value("playingFrom");
    if let Some(new) = from.as_str().and_then(|f| renamed(f, was, &zp::i18n::current())) {
        headless::set_plan_value("playingFrom", new.into());
        crate::player::player_bar::poke();
    }
}

fn renamed(from: &str, was: &Texts, now: &Texts) -> Option<String> {
    FROM.iter().find(|k| was.find(k) == Some(from)).map(|k| now.get(k).to_string())
}

pub fn smart_shuffle(items: Vec<Value>) -> Vec<Value> {
    stirred(items, &zp::played_today())
}

fn stirred(mut items: Vec<Value>, heard: &HashSet<String>) -> Vec<Value> {
    let rand = || {
        std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish()
    };
    for i in (1..items.len()).rev() {
        items.swap(i, (rand() % (i as u64 + 1)) as usize);
    }
    items.sort_by_key(|t| heard.contains(key(t)));
    let main = |t: &Value| {
        let a = t["artist"].as_str().unwrap_or("");
        a.split('•').next().unwrap_or("").trim().to_lowercase()
    };
    for i in 1..items.len() {
        if main(&items[i]) != main(&items[i - 1]) {
            continue;
        }
        let last = main(&items[i - 1]);
        let Some(j) = (i + 1..items.len()).find(|&j| main(&items[j]) != last) else { break };
        items.swap(i, j);
    }
    items
}

pub fn claim() -> u64 {
    SEQ.fetch_add(1, Ordering::Relaxed) + 1
}

pub fn current() -> u64 {
    SEQ.load(Ordering::Relaxed)
}

pub fn loaded(all: Vec<Value>, title: &str) {
    let mixed = headless::plan_value("shuffle").as_bool() == Some(true);
    append_tail(&if mixed { smart_shuffle(all) } else { all }, 0, title);
}

pub fn drop_tail() {
    SEQ.fetch_add(1, Ordering::Relaxed);
}

fn added_end(q: &[Value], i: usize) -> usize {
    let mut e = i + 1;
    while e < q.len() && q[e]["added"] == true {
        e += 1;
    }
    e.min(q.len())
}

fn shuffle_upcoming(mut q: Vec<Value>, i: usize, heard: &HashSet<String>) -> Vec<Value> {
    let end = added_end(&q, i);
    let mut top: Vec<Value> = q.drain(i.min(end)..end).collect();
    top.extend(stirred(q, heard));
    top
}

fn arrange(q: Vec<Value>, order: &[usize]) -> Vec<Value> {
    let mut left = vec![0; q.len()];
    order.iter().for_each(|&i| left[i] += 1);
    let mut q: Vec<Option<Value>> = q.into_iter().map(Some).collect();
    let one = |&i: &usize| {
        left[i] -= 1;
        if left[i] == 0 { q[i].take() } else { q[i].clone() }
    };
    order.iter().filter_map(one).collect()
}

fn key(t: &Value) -> &str {
    t["spotify"].as_str().or(t["id"].as_str()).unwrap_or("")
}

fn order_of(list: &[Value]) -> Value {
    list.iter().map(|t| Value::from(key(t))).collect()
}

fn unshuffle(all: &[Value], at0: usize, order: &Value) -> (Vec<usize>, usize) {
    let id = |i: usize| key(&all[i]);
    let suggested = |i: usize| all[i]["suggested"] == true;
    let queue: Vec<usize> = (0..all.len()).filter(|&i| !suggested(i) || i == at0).collect();
    let index = queue.iter().position(|&i| i == at0).unwrap_or(0);
    let after = &queue[(index + 1).min(queue.len())..];
    let run = &after[..after.iter().take_while(|&&i| all[i]["added"] == true).count()];
    let run_ids: HashSet<&str> = run.iter().map(|&i| id(i)).collect();
    let now: HashMap<&str, usize> = queue.iter().map(|&i| (id(i), i)).collect();
    let mut merged: Vec<usize> = order
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|k| k.as_str().filter(|k| !run_ids.contains(k)))
        .filter_map(|k| now.get(k).copied())
        .collect();
    let kept: HashSet<&str> = merged.iter().map(|&i| id(i)).collect();
    merged.extend(queue.iter().copied().filter(|&i| !kept.contains(id(i)) && !run_ids.contains(id(i)) && !suggested(i)));
    let current = queue.get(index).copied();
    let guest = current.filter(|&i| suggested(i));
    let from = if guest.is_some() { index.checked_sub(1).and_then(|p| queue.get(p).copied()) } else { current };
    let mut at = from.and_then(|f| merged.iter().position(|&i| id(i) == id(f))).map_or(-1, |p| p as isize);
    if let Some(cur) = guest {
        at += 1;
        merged.insert(at as usize, cur);
    }
    let at = at.max(0) as usize;
    let tail = merged.split_off((at + 1).min(merged.len()));
    merged.extend(run);
    merged.extend(tail);
    (merged, at)
}

pub fn toggle_shuffle() {
    let on = headless::plan_value("shuffle").as_bool().unwrap_or(false);
    let saved = headless::plan_value(ORDER);
    let order = headless::with_queue(|q, _| (!q.is_empty()).then(|| if on { Value::Null } else { order_of(q) }));
    let Some(order) = order else { return };
    MIX.with(|m| *m.borrow_mut() = Mix { on: Some(false), ..Mix::default() });
    headless::set_plan_value(ORDER, order);
    if !on {
        let heard = zp::played_today();
        headless::reorder(|q, i| (shuffle_upcoming(q, i, &heard), 0));
    } else if saved.is_array() {
        headless::reorder(|q, i| {
            let (order, at) = unshuffle(&q, i, &saved);
            (arrange(q, &order), at)
        });
    }
    headless::set_plan_value("shuffle", Value::from(!on));
    crate::player::player_bar::poke();
}

const MIX_EVERY: usize = 4;
const MIX_PICKS: usize = 5;

#[derive(Default)]
struct Mix {
    on: Option<bool>,
    seen: (u64, usize),
    asked: String,
}

thread_local! {
    static MIX: RefCell<Mix> = RefCell::default();
}

pub fn press_shuffle() {
    let on = headless::plan_value("shuffle").as_bool().unwrap_or(false);
    if on && !mix(on) {
        MIX.with(|m| *m.borrow_mut() = Mix { on: Some(true), ..Mix::default() });
        crate::player::player_bar::poke();
    } else {
        toggle_shuffle();
    }
}

pub fn mix(shuffle: bool) -> bool {
    let on = MIX.with(|m| {
        let mut m = m.borrow_mut();
        if !shuffle {
            *m = Mix::default();
            return false;
        }
        *m.on.get_or_insert_with(|| headless::with_queue(|q, _| q.iter().any(|t| t["suggested"] == true)))
    });
    if on {
        mix_more();
    }
    on
}

fn mix_more() {
    let now = (headless::queue_rev(), headless::upcoming(0).0);
    if MIX.with(|m| std::mem::replace(&mut m.borrow_mut().seen, now)) == now {
        return;
    }
    let Some(cur) = headless::with_queue(|q, i| q.get(i).filter(|_| wants_mix(q, i)).cloned()) else { return };
    let id = cur["id"].as_str().unwrap_or("").to_string();
    if MIX.with(|m| std::mem::replace(&mut m.borrow_mut().asked, id.clone())) == id {
        return;
    }
    let task = zp::rt::spawn(headless::similar_to(cur, innertube::native_lang()));
    let _ = slint::spawn_local(async move {
        let Ok(Ok(picks)) = task.await else { return };
        if MIX.with(|m| m.borrow().on) != Some(true) {
            return;
        }
        let next = headless::with_queue(|q, i| {
            let has = |id: &Value| q.iter().any(|t| t["id"] == *id);
            has(&Value::from(id.as_str())).then(|| {
                let fresh = picks.iter().filter(|t| !has(&t["id"])).take(MIX_PICKS).cloned();
                (mix_in(q, i, fresh.collect()), i)
            })
        });
        if let Some((q, i)) = next {
            crate::player::queue::edit(0, 0, q, i, true);
            crate::player::player_bar::poke();
        }
    });
}

fn wants_mix(q: &[Value], i: usize) -> bool {
    let left: Vec<&Value> = q[added_end(q, i).min(q.len())..].iter().filter(|t| t["similar"] != true).collect();
    left.len() >= MIX_EVERY && !left.iter().any(|t| t["suggested"] == true)
}

fn mix_in(q: &[Value], i: usize, picks: Vec<Value>) -> Vec<Value> {
    let end = added_end(q, i);
    let mut fresh = picks.into_iter();
    let mut run = 0;
    let mut out = Vec::with_capacity(q.len() + MIX_PICKS);
    for (n, t) in q.iter().enumerate() {
        out.push(t.clone());
        if n < end || t["similar"] == true {
            continue;
        }
        run = if t["suggested"] == true { 0 } else { run + 1 };
        if run < MIX_EVERY || q.get(n + 1).is_some_and(|t| t["suggested"] == true) {
            continue;
        }
        if let Some(mut p) = fresh.next() {
            run = 0;
            p["suggested"] = true.into();
            out.push(p);
        }
    }
    out
}

pub fn forget_shuffle() {
    if headless::plan_value("shuffle").as_bool() == Some(true) {
        toggle_shuffle();
    }
}

pub fn collection(card: Value, shuffle: bool) {
    let id = card["id"].as_str().unwrap_or("").to_string();
    if plain(&id) == "SE" {
        open_page(format!("collection:{id}"), Some(card));
        return;
    }
    let seq = SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    remember(format!("collection:{id}"), card.clone());
    let title = card["title"].as_str().unwrap_or("").to_string();
    let started: Arc<Mutex<Option<usize>>> = Arc::default();
    let hint = Arc::clone(&started);
    let name = title.clone();
    slint::Timer::single_shot(Duration::from_millis(700), move || {
        if SEQ.load(Ordering::Relaxed) == seq && hint.lock().is_ok_and(|s| s.is_none()) {
            let text = tr("openingPlaylist").replace("{name}", &name);
            toast::push_for(&text, Tone::Info, 2000);
        }
    });
    let first = Arc::clone(&started);
    let from = title.clone();
    let page_id = id.clone();
    let on_page = move |page: Value| {
        let items = page["items"].as_array().cloned().unwrap_or_default();
        if shuffle || items.is_empty() || SEQ.load(Ordering::Relaxed) != seq {
            return;
        }
        let Ok(mut f) = first.lock() else { return };
        if f.is_some() {
            return;
        }
        *f = Some(items.len());
        let (from, id) = (from.clone(), page_id.clone());
        let _ = slint::invoke_from_event_loop(move || {
            if SEQ.load(Ordering::Relaxed) == seq {
                start(items, 0, Some(from), Some(&id), Value::Null);
            }
        });
    };
    zp::rt::spawn(async move {
        let res = crate::library::recommendations::collection(card.clone(), on_page).await;
        let _ = slint::invoke_from_event_loop(move || {
            if SEQ.load(Ordering::Relaxed) != seq {
                return;
            }
            let all = match res {
                Ok(r) => r["items"].as_array().cloned().unwrap_or_default(),
                Err(e) => {
                    zp::diag::warn(format!("[app] collection: {e}"));
                    let why = crate::integrations::spotify::error(&e).unwrap_or_else(|| tr("playlistOpenFailed"));
                    toast::push(&why, Tone::Error);
                    return;
                }
            };
            let shown = started.lock().ok().and_then(|s| *s);
            let mix = plain(card["id"].as_str().unwrap_or("")).to_string();
            let first = all.first().and_then(|t| t["id"].as_str()).unwrap_or("").to_string();
            match shown {
                Some(n) => append_tail(&all, n, &title),
                None if all.is_empty() => {
                    open_page(
                        format!("collection:{}", card["id"].as_str().unwrap_or("")),
                        Some(card),
                    );
                }
                None if shuffle => {
                    let order = order_of(&all);
                    start(smart_shuffle(all), 0, Some(title), Some(&id), order);
                }
                None => start(all, 0, Some(title), Some(&id), Value::Null),
            }
            if innertube::is_generated_mix_id(&mix) {
                crate::player::radio_tuning::load(&first, Some(&mix));
            }
        });
    });
}

pub fn folder(cards: Vec<Value>, title: String, shuffle: bool) {
    let seq = SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    toast::push_for(&tr("openingPlaylist").replace("{name}", &title), Tone::Info, 2000);
    let _ = slint::spawn_local(async move {
        let (mut all, mut seen) = (Vec::<Value>::new(), HashSet::<String>::new());
        let mut failed = false;
        for part in cards.chunks(4) {
            let asked: Vec<_> = part.iter().map(|c| zp::rt::spawn(crate::library::recommendations::collection(c.clone(), |_| ()))).collect();
            for task in asked {
                let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
                if SEQ.load(Ordering::Relaxed) != seq {
                    return;
                }
                let had = all.len();
                match got {
                    Ok(page) => all.extend(new_tracks(&page, &mut seen)),
                    Err(e) => {
                        zp::diag::warn(format!("[app] folder: {e}"));
                        failed = true;
                    }
                }
                if shuffle || all.len() == had {
                    continue;
                }
                if had == 0 {
                    start(all.clone(), 0, Some(title.clone()), None, Value::Null);
                } else {
                    append_tail(&all, had, &title);
                }
            }
        }
        if failed {
            toast::push(&tr("playlistOpenFailed"), Tone::Error);
        } else if all.is_empty() {
            toast::push(&tr("collectionEmptyDesc"), Tone::Info);
        }
        if shuffle && !all.is_empty() {
            let order = order_of(&all);
            start(smart_shuffle(all), 0, Some(title), None, order);
        }
    });
}

fn new_tracks(page: &Value, seen: &mut HashSet<String>) -> Vec<Value> {
    let items = page["items"].as_array().into_iter().flatten();
    items.filter(|t| seen.insert(key(t).to_string())).cloned().collect()
}

pub fn artist_from(avatar: &Value, header: &Value, sections: &[Value], mode: &str) {
    let name = header["name"]
        .as_str()
        .filter(|n| !n.is_empty())
        .or(avatar["title"].as_str())
        .unwrap_or("")
        .to_string();
    let card = |id: &str| {
        json!({ "id": id, "type": "artist", "artistId": avatar["id"], "title": name, "artist": name,
            "cover": crate::graphics::covers::url(avatar, crate::graphics::covers::Size::Medium),
            "coverSmall": avatar["coverSmall"], "coverLarge": avatar["coverLarge"] })
    };
    if let (true, Some(radio)) = (mode == "radio", header["radioId"].as_str()) {
        collection(card(radio), false);
        return;
    }
    if let Some(songs) = header["songsId"].as_str() {
        collection(card(songs), mode == "shuffle");
        return;
    }
    let top: Vec<Value> = sections
        .iter()
        .find(|s| s["title"] == header["songsTitle"])
        .and_then(|s| s["items"].as_array().cloned())
        .unwrap_or_default();
    let shuffle = mode == "shuffle";
    let list = if shuffle {
        smart_shuffle(top.clone())
    } else {
        top.clone()
    };
    let Some(first) = list.first().cloned() else {
        return open_page(format!("browse:{}", avatar["id"].as_str().unwrap_or("")), Some(avatar.clone()));
    };
    tracks(&first, &list, Some(&name));
    if shuffle {
        headless::set_plan_value("shuffle", Value::from(true));
        headless::set_plan_value(ORDER, order_of(&top));
    }
}

pub fn artist(avatar: Value, mode: &'static str) {
    let id = avatar["id"].as_str().unwrap_or("").to_string();
    if own_page(&id) {
        return collection(avatar, mode == "shuffle");
    }
    let seq = claim();
    zp::rt::spawn(async move {
        let page = match zp::spotify_catalog::is_id(&id) {
            true => zp::spotify_catalog::artist(&id).await,
            false => innertube::artist_native(id).await,
        };
        let _ = slint::invoke_from_event_loop(move || match page {
            _ if current() != seq => {}
            Ok(p) if !p["header"].is_null() => {
                let sections = p["sections"].as_array().cloned().unwrap_or_default();
                artist_from(&avatar, &p["header"], &sections, mode);
            }
            _ => toast::push(&tr("loadFailed"), Tone::Error),
        });
    });
}

fn append_tail(all: &[Value], first: usize, title: &str) {
    if all.len() <= first || headless::plan_value("playingFrom").as_str() != Some(title) {
        return;
    }
    let (len, have) = headless::with_queue(|q, _| {
        let ids: HashSet<String> = q.iter().map(|t| key(t).to_string()).collect();
        (q.len(), ids)
    });
    let tail: Vec<Value> = all[first..]
        .iter()
        .filter(|t| !have.contains(t["id"].as_str().unwrap_or("")))
        .cloned()
        .collect();
    let _ = headless::edit_queue(headless::QueueEdit {
        base: headless::queue_rev(),
        full: false,
        start: len,
        delete: 0,
        insert: tail,
        index: None,
    });
    crate::player::player_bar::poke();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_folder_takes_a_repeated_track_once() {
        let page = |ids: &[&str]| json!({ "items": ids.iter().map(|id| json!({ "id": id })).collect::<Vec<_>>() });
        let mut seen = HashSet::new();
        assert_eq!(new_tracks(&page(&["a", "b", "a"]), &mut seen).len(), 2);
        assert_eq!(new_tracks(&page(&["b", "c"]), &mut seen), [json!({ "id": "c" })]);
        assert!(new_tracks(&Value::Null, &mut seen).is_empty());
    }

    #[test]
    fn songs_added_by_hand_outlive_the_queue_they_were_added_to() {
        let t = |id: &str| json!({ "id": id });
        let hand = |id: &str| json!({ "id": id, "added": true });
        let old = [hand("z"), t("a"), hand("b"), hand("y"), t("c"), hand("d")];
        let ids = |q: Vec<Value>| q.iter().map(|t| key(t).to_string()).collect::<String>();
        assert_eq!(ids(with_added(vec![t("x"), t("y"), t("w")], 1, &old, 1)), "xybw");
        assert_eq!(ids(with_added(vec![t("x")], 0, &old, 5)), "x");
        assert_eq!(ids(with_added(vec![t("x")], 0, &[], 0)), "x");
        assert!(with_added(Vec::new(), 0, &old, 1).is_empty());
    }

    #[test]
    fn a_card_with_an_artist_opens_the_page() {
        let label = |kind: &str, id: &str| hero_label(&json!({ "type": kind, "id": id }));
        assert_eq!(label("artist", "UCx"), tr("ctxGoToArtist"));
        assert_eq!(label("artist", &format!("{}x", zp::LOCAL_PAGE)), tr("play"));
        assert_eq!(label("track", "abc-_123456"), tr("play"));
        assert_eq!(label("album", "MPREx"), tr("play"));
    }

    #[test]
    fn a_new_language_renames_our_lists_only() {
        let (en, pl) = (zp::i18n::texts("en"), zp::i18n::texts("pl"));
        for k in FROM {
            assert!(renamed(en.get(k), &en, &pl).is_some_and(|t| !t.is_empty()), "{k}");
        }
        assert_eq!(renamed(en.get("quickPicks"), &en, &pl).as_deref(), Some(pl.get("quickPicks")));
        assert_eq!(renamed("Road trip", &en, &pl), None);
    }

    #[test]
    fn radios_play_and_albums_open_a_page() {
        assert!(!has_page("RDAMVMabc"));
        assert!(has_page("VLRDCLAK5uy_x"));
        assert!(has_page("OLAK5uy_x"));
        assert!(has_page("RDPN"));
    }

    #[test]
    fn songs_from_today_wait_at_the_end_of_a_shuffle() {
        let items: Vec<Value> = (0..20).map(|i| json!({ "id": i.to_string(), "artist": format!("a{i}") })).collect();
        let heard: HashSet<String> = (0..5).map(|i: i32| i.to_string()).collect();
        let out = stirred(items, &heard);
        assert!(out[15..].iter().all(|t| heard.contains(key(t))));
    }

    #[test]
    fn unshuffle_restores_order_around_the_playing_track() {
        let t = |id: &str| json!({ "id": id });
        let original = json!(["a", "b", "c", "d", "usunięty"]);
        let mut added = t("x");
        added["added"] = json!(true);
        let shuffled = vec![t("b"), added.clone(), t("d"), t("a"), t("c")];
        let up = shuffle_upcoming(shuffled.clone(), 0, &HashSet::new());
        assert_eq!(up[..2], shuffled[..2]);
        let back = |q: &[Value], order: &Value| {
            let (idx, at) = unshuffle(q, 0, order);
            let ids = arrange(q.to_vec(), &idx).into_iter().map(|v| v["id"].as_str().unwrap().to_string());
            (ids.collect::<Vec<_>>(), at)
        };
        assert_eq!(back(&shuffled, &original), (["a", "b", "x", "c", "d"].map(String::from).to_vec(), 1));
        assert_eq!(back(&[t("a"), t("b"), t("a")], &json!(["a", "b", "a"])).0, ["a", "b", "a"]);
        let mut matched = shuffled.clone();
        matched[4] = json!({ "id": "yt", "spotify": "c" });
        assert_eq!(back(&matched, &original).0, ["a", "b", "x", "yt", "d"]);
    }

    #[test]
    fn suggestions_come_every_four_source_tracks() {
        let t = |id: String| json!({ "id": id });
        let mut q: Vec<Value> = (0..12).map(|i| t(format!("s{i}"))).collect();
        q[1]["added"] = json!(true);
        q[11]["similar"] = json!(true);
        assert!(wants_mix(&q, 0));
        let out = mix_in(&q, 0, (0..5).map(|i| t(format!("p{i}"))).collect());
        let ids: Vec<&str> = out.iter().map(|v| v["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["s0", "s1", "s2", "s3", "s4", "s5", "p0", "s6", "s7", "s8", "s9", "p1", "s10", "s11"]);
        assert_eq!(out[6]["suggested"], true);
        assert!(!wants_mix(&out, 0));
        assert!(!wants_mix(&out, 11));
    }

    #[test]
    fn shuffle_keeps_every_track() {
        let items: Vec<Value> = ["A", "A", "B", "B", "C", "C"]
            .iter()
            .enumerate()
            .map(|(i, a)| json!({ "id": i, "artist": a }))
            .collect();
        let mut out = smart_shuffle(items.clone());
        out.sort_by_key(|t| t["id"].as_u64());
        assert_eq!(out, items);
    }
}
