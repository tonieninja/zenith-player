//! Rząd „Ostatnio słuchane” na górze Głównej: skąd grała kolejka, starsza historia i przypięte.
use crate::covers::{self, Size};
use crate::playerview::video_id;
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, MenuItem, Recent, RecentTile};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use zenith_player_lib::{self as zp, innertube, prefs};

const KEY: &str = "zenith_recent";
/// Klucz ukrytej półki, wspólny z półkami Głównej.
const SHELF: &str = "recent";
const TILES: usize = 8;
const KEEP: usize = 24;
// przypięte dostają co najmniej tyle miejsc, choć same ostatnie zapełniłyby cały rząd
const PINS: usize = 2;
const COVER: f32 = 44.0;

thread_local! {
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static NOTED: RefCell<Option<Vec<Value>>> = const { RefCell::new(None) };
    static SHOWN: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
    static ROWS: Rc<VecModel<RecentTile>> = Rc::default();
    static GEN: Cell<u64> = const { Cell::new(0) };
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

/// Playlisty różnią się adresem, a album i wykonawca nazwą, bo stara historia zna tylko ją.
fn key(t: &Value) -> String {
    match s(t, "type") {
        "playlist" => s(t, "id").trim_start_matches("VL").to_string(),
        kind => format!("{kind}:{}", s(t, "title").trim().to_lowercase()),
    }
}

fn noted() -> Vec<Value> {
    NOTED.with_borrow_mut(|n| {
        n.get_or_insert_with(|| {
            let saved = prefs::value(KEY).and_then(|v| serde_json::from_str(&v).ok());
            saved.unwrap_or_default()
        })
        .clone()
    })
}

fn save(all: Vec<Value>) {
    prefs::put_later(KEY, Value::from(all.clone()).to_string());
    NOTED.set(Some(all));
}

/// Utwór bez własnej strony (półka, radio, wyniki) liczy się jako jego wykonawca albo audycja.
fn of_track(t: &Value) -> Option<Value> {
    // stacja radiowa nie ma strony, a w miejscu wykonawcy stoi lecący utwór
    if zp::live::is_id(s(t, "id")) {
        return None;
    }
    let cover = covers::url(t, Size::Medium);
    let show = s(t, "show");
    if !show.is_empty() {
        return Some(json!({ "id": show, "type": "podcast", "title": s(t, "artist"), "cover": cover }));
    }
    let name = crate::trackmenu::first_artist(t);
    let (id, video) = (s(t, "artistId"), s(t, "id"));
    let known = !name.is_empty() && (!id.is_empty() || video_id(video));
    known.then(|| json!({ "id": id, "type": "artist", "title": name, "cover": cover, "video": video }))
}

fn of_page(page: &str, card: &Value, from: &str, t: &Value) -> Value {
    let kind = match s(card, "type") {
        "" if page.starts_with("MPRE") || page.starts_with("OLAK5uy") => "album",
        "" => "playlist",
        kind => kind,
    };
    let or = |a: &str, b: &str| if a.is_empty() { b.to_string() } else { a.to_string() };
    // wykonawca gra ze swojej listy utworów, a kafelek ma otworzyć jego stronę
    let id = if kind == "artist" { or(s(card, "artistId"), page) } else { page.to_string() };
    json!({
        "id": id, "type": kind, "title": or(s(card, "title"), from),
        "artist": if kind == "artist" { "" } else { s(card, "artist") },
        "cover": or(&covers::url(card, Size::Medium), &covers::url(t, Size::Medium)),
    })
}

/// Kolejka ruszyła: `page` to strona, z której gra, `from` jej nazwa.
pub fn started(page: Option<&str>, from: Option<&str>, track: Option<&Value>) {
    if !crate::settings::plugin_on("play-history") || zp::native_audio::is_private() {
        return;
    }
    let Some(t) = track else { return };
    let made = match page.filter(|p| !p.is_empty()) {
        Some(p) => {
            let card = crate::play::card(&format!("collection:{p}")).unwrap_or_default();
            Some(of_page(p, &card, from.unwrap_or(""), t))
        }
        None => of_track(t),
    };
    let Some(mut e) = made.filter(|e| !s(e, "title").is_empty()) else { return };
    e["at"] = zp::now_ms().into();
    let mut all = noted();
    all.retain(|x| key(x) != key(&e));
    all.insert(0, e);
    all.truncate(KEEP);
    save(all);
}

/// Historia wyczyszczona: rząd znika razem z nią.
pub fn forget() {
    NOTED.set(Some(Vec::new()));
    prefs::clear(KEY);
}

/// Odtworzenia sprzed pierwszego zapisanego startu znają tylko nazwy; adres znajduje się przy kliknięciu.
fn from_history(noted: &[Value]) -> Vec<Value> {
    let before = noted.last().and_then(|t| t["at"].as_i64()).unwrap_or(i64::MAX);
    let plays = zp::recent_plays(before, TILES);
    let tile = |p: zp::RecentPlay| {
        let by = json!({ "artist": p.artist });
        let name = crate::trackmenu::first_artist(&by);
        let (kind, title) = if p.album.is_empty() { ("artist", name.clone()) } else { ("album", p.album) };
        let cover = covers::url(&json!({ "id": p.id }), Size::Medium);
        let artist = if kind == "album" { name } else { String::new() };
        json!({ "id": "", "type": kind, "title": title, "artist": artist, "cover": cover, "video": p.id })
    };
    plays.into_iter().filter(|p| video_id(&p.id)).map(tile).filter(|t| !s(t, "title").is_empty()).collect()
}

/// Ostatnie bez powtórek, a za nimi przypięte, których wśród nich nie ma; bez historii nic.
fn compose(recent: Vec<Value>, pins: &[Value]) -> Vec<Value> {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<Value> = recent.into_iter().filter(|t| seen.insert(key(t))).collect();
    if out.is_empty() {
        return out;
    }
    let mut extra: Vec<Value> = pins.iter().filter(|p| !out.iter().take(TILES).any(|t| key(t) == key(p))).cloned().collect();
    extra.truncate(TILES.saturating_sub(out.len()).max(PINS));
    out.truncate(TILES - extra.len());
    out.extend(extra);
    out
}

/// Wejście na Główną: kafelki liczą się od nowa, a bez zmian zostają te same okładki.
pub fn fill(w: &AppWindow) {
    if !crate::settings::plugin_on("play-history") || crate::home::hides(SHELF) {
        return show(w, Vec::new());
    }
    let noted = noted();
    let pins = crate::library::shelf()["pins"].as_array().cloned().unwrap_or_default();
    let task = zp::rt::spawn_blocking(move || {
        let mut all = noted.clone();
        if all.len() < TILES {
            all.extend(from_history(&noted));
        }
        let keep = zp::filters::Keep::now();
        all.retain(|t| keep.shows(t, None));
        compose(all, &pins)
    });
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        if let (Ok(list), Some(w)) = (task.await, weak.upgrade()) {
            show(&w, list);
        }
    });
}

fn show(w: &AppWindow, list: Vec<Value>) {
    let same = SHOWN.with_borrow(|s| s.len() == list.len() && s.iter().zip(&list).all(|(a, b)| key(a) == key(b)));
    let shelf = crate::library::shelf();
    let pinned = |t: &Value| crate::library::is_pinned(&shelf, s(t, "id")) && !s(t, "id").is_empty();
    let rows = ROWS.with(Rc::clone);
    if same {
        for (i, t) in list.iter().enumerate() {
            if let Some(row) = rows.row_data(i).filter(|r| r.pinned != pinned(t)) {
                rows.set_row_data(i, RecentTile { pinned: pinned(t), ..row });
            }
        }
        SHOWN.set(list);
        return;
    }
    let tile = |t: &Value| RecentTile {
        title: s(t, "title").into(),
        sub: if s(t, "type") == "artist" { tr("typeArtist") } else { s(t, "artist").to_string() }.into(),
        round: s(t, "type") == "artist",
        pinned: pinned(t),
        ..RecentTile::default()
    };
    rows.set_vec(list.iter().map(tile).collect::<Vec<_>>());
    SHOWN.set(list);
    covers_for(w);
}

/// Okładki w pikselach ekranu; także po zmianie skali.
pub fn covers_for(w: &AppWindow) {
    let px = (COVER * w.window().scale_factor()).round().max(1.0) as u32;
    let gen = GEN.get() + 1;
    GEN.set(gen);
    let of = |t: &Value| (covers::url(t, Size::Medium), s(t, "cover").to_string());
    let urls: Vec<(String, String)> = SHOWN.with_borrow(|l| l.iter().map(of).collect());
    for (i, (url, song)) in urls.into_iter().enumerate() {
        zp::rt::spawn(async move {
            let side = covers::cache_px(px);
            let mut photo = std::pin::pin!(covers::get(side, url.clone()));
            let mut got = None;
            let artist = url != song && !song.is_empty();
            if artist {
                // pytanie o zdjęcie wykonawcy trwa do kilkunastu sekund, a okładka jego utworu leży zwykle na dysku
                got = tokio::time::timeout(Duration::from_millis(300), &mut photo).await.ok();
                if !matches!(got, Some((Some(_), _))) {
                    put_cover(i, gen, px, covers::get(side, song.clone()).await.0, &song).await;
                }
            }
            let (bytes, lost) = match got {
                Some(got) => got,
                None => photo.await,
            };
            // wykonawca bez zdjęcia zostaje przy okładce swojego utworu
            if bytes.is_some() || !artist {
                put_cover(i, gen, px, bytes, &url).await;
            }
            if lost {
                let _ = slint::invoke_from_event_loop(move || again(gen));
            }
        });
    }
}

async fn put_cover(i: usize, gen: u64, px: u32, bytes: Option<Vec<u8>>, url: &str) {
    // miniatura filmu ma pasy, jak na kartach półek
    let zoom = if url.contains("i.ytimg.com/vi/") { 1.34 } else { 1.0 };
    let fitted = move || bytes.and_then(|b| covers::fit(&b, px, px, zoom)).unwrap_or_else(|| covers::stub(px, px));
    let Ok(buf) = zp::rt::heavy(fitted).await else { return };
    let _ = slint::invoke_from_event_loop(move || {
        let rows = ROWS.with(Rc::clone);
        if let Some(row) = rows.row_data(i).filter(|_| GEN.get() == gen) {
            rows.set_row_data(i, RecentTile { cover: Image::from_rgb8(buf), has_cover: true, ..row });
        }
    });
}

/// Pierwszy zmienia numer, więc cały rząd pyta raz; gotowe okładki leżą już na dysku.
fn again(gen: u64) {
    if GEN.get() == gen {
        covers::later(move || {
            if GEN.get() == gen {
                WINDOW.with_borrow(slint::Weak::upgrade).iter().for_each(covers_for);
            }
        });
    }
}

fn at(i: i32) -> Option<Value> {
    SHOWN.with_borrow(|l| l.get(i.max(0) as usize).cloned())
}

/// Kafelek z adresem strony; wpis ze starej historii pyta o niego YouTube po utworze.
fn settled(w: &AppWindow, mut t: Value, f: impl FnOnce(&AppWindow, Value) + 'static) {
    if !s(&t, "id").is_empty() {
        return f(w, t);
    }
    let task = zp::rt::spawn(innertube::track_refs_native(s(&t, "video").to_string()));
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        let refs = task.await.ok().and_then(Result::ok).unwrap_or_default();
        let id = s(&refs, if s(&t, "type") == "album" { "albumId" } else { "artistId" });
        let Some(w) = weak.upgrade() else { return };
        // teledysk nie zna swojego albumu, a wyszukiwarka zwykle tak
        if id.is_empty() {
            let query = format!("search:{} {}", s(&t, "title"), s(&t, "artist"));
            return w.global::<crate::ui::Nav>().invoke_go(query.trim().into());
        }
        t["id"] = id.into();
        f(&w, t);
    });
}

fn play(t: Value, shuffle: bool) {
    match s(&t, "type") {
        "artist" => crate::play::artist(t, if shuffle { "shuffle" } else { "radio" }),
        _ => crate::play::collection(t, shuffle),
    }
}

fn menu(w: &AppWindow, i: i32, anchor: [f32; 4]) {
    let Some(t) = at(i) else { return };
    let item = |key: &str, label: String| MenuItem { key: key.into(), label: label.into(), ..MenuItem::default() };
    let pinned = !s(&t, "id").is_empty() && crate::library::is_pinned(&crate::library::shelf(), s(&t, "id"));
    let mut items = vec![
        item("play", tr("play")),
        item("shuffle", tr("shuffle")),
        item("pin", tr(if pinned { "unpin" } else { "pin" })),
    ];
    if noted().iter().any(|x| key(x) == key(&t)) {
        items.push(item("remove", tr("recentRemove")));
    }
    crate::menu::open(w, "recent", anchor, items, move |w, k| match k {
        "play" | "shuffle" => {
            let shuffle = k == "shuffle";
            settled(w, t.clone(), move |_, t| play(t, shuffle));
        }
        "pin" => settled(w, t.clone(), |w, t| {
            crate::library::pin_and_tell(&t);
            fill(w);
        }),
        "remove" => {
            let mut all = noted();
            let Some(at) = all.iter().position(|x| key(x) == key(&t)) else { return };
            let gone = all.remove(at);
            save(all);
            fill(w);
            let text = tr("pmRemoved").replace("{count}", s(&t, "title"));
            toast::push_action(&text, Tone::Success, 6000, &tr("undo"), move |w| {
                let mut all = noted();
                // zagrany w międzyczasie stoi już na początku
                if !all.iter().any(|x| key(x) == key(&gone)) {
                    all.insert(at.min(all.len()), gone.clone());
                    save(all);
                }
                fill(w);
            });
        }
        _ => {}
    });
}

fn hide(w: &AppWindow) {
    let title = tr("recentTitle");
    crate::home::hide_key(SHELF, &title);
    show(w, Vec::new());
    let undo = |w: &AppWindow| {
        crate::home::show_key(SHELF);
        fill(w);
    };
    toast::push_action(&tr("shelfHidden").replace("{name}", &title), Tone::Info, 5000, &tr("undo"), undo);
}

pub fn install(w: &AppWindow) {
    WINDOW.set(w.as_weak());
    let r = w.global::<Recent>();
    r.set_tiles(ModelRc::from(ROWS.with(Rc::clone)));
    let with = |f: fn(&AppWindow)| {
        let weak = w.as_weak();
        move || weak.upgrade().iter().for_each(f)
    };
    r.on_hide(with(hide));
    let weak = w.as_weak();
    r.on_open(move |i, now| {
        let (Some(w), Some(t)) = (weak.upgrade(), at(i)) else { return };
        settled(&w, t, move |w, t| if now { play(t, false) } else { crate::library::open_pin(w, &t) });
    });
    let weak = w.as_weak();
    r.on_menu(move |i, x, y| {
        if let Some(w) = weak.upgrade() {
            menu(&w, i, [x, y, 0.0, 0.0]);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_or_a_track_becomes_a_tile() {
        let t = json!({ "id": "abc-_123456", "type": "track", "artist": "Ann, Bob • 3M", "cover": "c" });
        let a = of_track(&t).unwrap();
        assert_eq!((s(&a, "type"), s(&a, "title"), s(&a, "video")), ("artist", "Ann", "abc-_123456"));
        assert!(of_track(&json!({ "id": "plik", "artist": "Ann" })).is_none());
        let card = json!({ "type": "artist", "artistId": "UCx", "title": "Ann" });
        assert_eq!(s(&of_page("VLsongs", &card, "", &t), "id"), "UCx");
        let p = of_page("MPREb_x", &Value::Null, "LP", &t);
        assert_eq!((s(&p, "type"), s(&p, "title"), s(&p, "cover")), ("album", "LP", "c"));
    }

    #[test]
    fn pins_follow_the_recent_and_never_show_alone() {
        let a = |n: usize| json!({ "id": format!("MPRE{n}"), "type": "album", "title": format!("A{n}") });
        let pin = |n: usize| json!({ "id": format!("PL{n}"), "type": "playlist", "title": "P" });
        assert!(compose(vec![], &[pin(1)]).is_empty());
        let full = compose((0..10).map(a).collect(), &[a(0), pin(1), pin(2), pin(3)]);
        assert_eq!((full.len(), s(&full[5], "id"), s(&full[6], "id")), (TILES, "MPRE5", "PL1"));
        // ten sam album ze startu i ze starej historii to jeden kafelek
        let few = compose(vec![a(1), json!({ "id": "", "type": "album", "title": "a1" })], &[pin(1), pin(2), pin(3)]);
        assert_eq!(few.len(), 4);
    }
}
