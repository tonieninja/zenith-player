// Podsumowanie słuchania i jego baner na Głównej.
use crate::covers::{self, Size};
use crate::rhythm::{ymd, Day};
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Nav, Recap, RecapHour, RecapRow, RecapTile};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use zenith_player_lib::{self as zp, cover_cache, innertube, prefs};

const HIDDEN_KEY: &str = "zenith_recap_banner_hidden";
const SHOWN_TRACKS: usize = 5;
const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Period {
    Year,
    Days30,
    LastYear,
    All,
    Range(Day, Day),
}

const PERIODS: [(Period, &str); 5] = [
    (Period::Year, "recapYear"),
    (Period::Days30, "recap30"),
    (Period::LastYear, "recapLastYear"),
    (Period::All, "recapAll"),
    // dni podaje słuchacz, zanim ten okres się wczyta
    (Period::Range((0, 0, 0), (0, 0, 0)), "recapRange"),
];
const RANGE: usize = 4;

#[derive(Default)]
struct St {
    gen: u64,
    period: usize,
    year: i32,
    range: Option<(Day, Day)>,
    // wszystkie do zapisu (do 50), okno pokazuje pierwsze pięć
    tracks: Vec<Value>,
    artists: Vec<Value>,
    albums: Vec<Value>,
    busy: bool,
}

thread_local! {
    static ST: Box<RefCell<St>> = Box::default();
    static TRACKS: RefCell<Rc<VecModel<RecapRow>>> = RefCell::default();
    static ALBUMS: RefCell<Rc<VecModel<RecapRow>>> = RefCell::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

/// Intl.NumberFormat dla liczb całkowitych; pl, es i it dzielą dopiero od pięciu cyfr.
fn num(n: u64, lang: &str) -> String {
    let sep = match lang {
        "pl" => '\u{a0}',
        "fr" => '\u{202f}',
        "en" => ',',
        _ => '.',
    };
    let digits = n.to_string();
    if digits.len() < 4 || (digits.len() == 4 && matches!(lang, "pl" | "es" | "it")) {
        return digits;
    }
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// recapYear: rok, którego dotyczy okres, albo None dla okresów bez roku.
fn year_of(p: Period, now: i32) -> Option<i32> {
    match p {
        Period::Year => Some(now),
        Period::LastYear => Some(now - 1),
        _ => None,
    }
}

/// Grudzień zaprasza do bieżącego roku, styczeń do minionego.
fn banner_of(y: i32, m: u32) -> Option<(Period, i32)> {
    match m {
        12 => Some((Period::Year, y)),
        1 => Some((Period::LastYear, y - 1)),
        _ => None,
    }
}

/// granice w czasie lokalnym, bo „ten rok” zaczyna się o północy u słuchacza.
fn bounds(p: Period, y: i32) -> Result<(i64, i64), String> {
    let end = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
        + 1;
    let start = |y| zp::local_midnight(y, 1, 1);
    Ok(match p {
        Period::Year => (start(y)?, end),
        Period::LastYear => (start(y - 1)?, start(y)?),
        Period::Days30 => (end - 30 * DAY_MS, end),
        Period::All => (0, end),
        Period::Range(a, b) => crate::rhythm::bounds(a, b)?,
    })
}

fn read(p: Period, y: i32) -> Result<Value, String> {
    let (from, to) = bounds(p, y)?;
    let mut v = serde_json::to_value(zp::listening_recap(from, to)?).map_err(|e| e.to_string())?;
    v["rhythm"] = serde_json::to_value(zp::listening_rhythm(from, to)?).map_err(|e| e.to_string())?;
    Ok(v)
}

fn period_at(i: usize) -> Period {
    match ST.with(|s| s.borrow().range) {
        Some((a, b)) if i == RANGE => Period::Range(a, b),
        _ => PERIODS[i].0,
    }
}

/// Zakres z okna albo z kalendarza.
pub fn range(w: &AppWindow, a: Day, b: Day) {
    ST.with(|s| s.borrow_mut().range = Some((a, b)));
    load(w, RANGE);
}

/// Dane pokazanego okresu jeszcze raz, do obrazka; widok trzyma tylko gotowe napisy.
pub fn read_again(w: &AppWindow) -> (tokio::task::JoinHandle<Result<Value, String>>, String) {
    let (period, year) = ST.with(|s| (s.borrow().period, s.borrow().year));
    let p = period_at(period);
    (zp::rt::spawn_blocking(move || read(p, year)), w.global::<Recap>().get_heading().into())
}

fn heading(i: usize, y: i32) -> String {
    let (p, label) = (period_at(i), PERIODS[i].1);
    if let Period::Range(a, b) = p {
        return crate::rhythm::title(a, b, &innertube::native_lang());
    }
    year_of(p, y).map_or_else(|| tr(label), |y| tr("recapYour").replace("{year}", &y.to_string()))
}

pub fn open(w: &AppWindow) {
    // w styczniu „ten rok” ma kilka dni, więc podsumowanie otwiera się na minionym
    let january = zp::today_local().is_ok_and(|d| d.1 == 1);
    let r = w.global::<Recap>();
    r.set_periods(model(PERIODS.iter().map(|p| tr(p.1).into()).collect::<Vec<SharedString>>()));
    load(w, if january { 2 } else { 0 });
}

/// Inna zakładka na wierzchu: okładki i listy zwalniają pamięć.
pub fn hide(w: &AppWindow) {
    if w.global::<Nav>().get_tab() != "recap" {
        return;
    }
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.gen += 1;
        s.tracks.clear();
    });
    clear(w);
}

fn clear(w: &AppWindow) {
    let r = w.global::<Recap>();
    TRACKS.with(|t| *t.borrow_mut() = Rc::default());
    ALBUMS.with(|t| *t.borrow_mut() = Rc::default());
    r.set_tracks(ModelRc::default());
    r.set_albums(ModelRc::default());
    r.set_artists(ModelRc::default());
    r.set_tiles(ModelRc::default());
    r.set_hours(ModelRc::default());
    crate::rhythm::clear(w);
}

fn load(w: &AppWindow, period: usize) {
    let today = zp::today_local().map_or(0, |d| d.0);
    let gen = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.gen += 1;
        s.period = period;
        s.year = today;
        s.tracks.clear();
        s.gen
    });
    let r = w.global::<Recap>();
    r.set_period(period as i32);
    r.set_heading(heading(period, today).into());
    r.set_state(0);
    clear(w);
    let p = period_at(period);
    let task = zp::rt::spawn_blocking(move || read(p, today));
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        let Some(w) = weak.upgrade().filter(|_| ST.with(|s| s.borrow().gen) == gen) else { return };
        match got {
            Ok(v) => show(&w, &v),
            Err(e) => {
                zp::diag::warn(format!("[app] recap: {e}"));
                w.global::<Recap>().set_state(2);
            }
        }
    });
}

fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map_or(&[], Vec::as_slice)
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

fn show(w: &AppWindow, v: &Value) {
    let lang = innertube::native_lang();
    let n = |x: &Value| num(x.as_u64().unwrap_or(0), &lang);
    let minutes = |x: &Value| tr("recapMin").replace("{n}", &n(x));
    let r = w.global::<Recap>();
    if v["plays"].as_u64().unwrap_or(0) == 0 {
        r.set_state(3);
        return;
    }
    let mut tiles: Vec<RecapTile> = ["minutes", "plays", "artists", "tracks", "newArtists", "streak"]
        .iter()
        .zip(["recapMinutes", "recapPlays", "recapArtists", "recapTracks", "recapNewArtists", "recapStreak"])
        .filter(|(k, _)| !v[**k].is_null())
        .map(|(k, label)| RecapTile { value: n(&v[*k]).into(), label: tr(label).into(), small: false })
        .collect();
    let busiest = &v["busiestDay"];
    if let Some((y, m, d)) = busiest["date"].as_str().and_then(ymd) {
        tiles.push(RecapTile {
            value: crate::ago::long_date(&lang, y, m, d).into(),
            label: format!("{}\n{}", tr("recapBusiestDay"), minutes(&busiest["minutes"])).into(),
            small: true,
        });
    }
    tiles.extend(crate::rhythm::records(&v["rhythm"], &lang));
    r.set_tiles(model(tiles));
    crate::rhythm::show(w, &v["rhythm"], &lang);
    let row = |name: String, sub: String, meta: String| RecapRow {
        name: name.into(),
        sub: sub.into(),
        meta: meta.into(),
        ..RecapRow::default()
    };
    let artists = list(v, "topArtists").iter().map(|a| row(s(a, "name"), String::new(), format!("×{}", n(&a["plays"]))));
    r.set_artists(model(artists.collect()));
    // odsłuchy ze starego importu Last.fm nie mają id, więc nie da się ich zagrać ani zapisać
    let top: Vec<&Value> = list(v, "topTracks").iter().filter(|t| !s(t, "id").is_empty()).collect();
    let rows = top.iter().take(SHOWN_TRACKS).map(|t| row(s(t, "title"), s(t, "artist"), format!("×{}", n(&t["plays"]))));
    let rows = Rc::new(VecModel::from(rows.collect::<Vec<_>>()));
    TRACKS.with(|t| *t.borrow_mut() = rows.clone());
    r.set_tracks(ModelRc::from(rows));
    let as_track = |t: &Value| {
        json!({ "id": t["id"], "type": "track", "title": t["title"], "artist": t["artist"], "cover": "" })
    };
    let tracks: Vec<Value> = top.iter().map(|t| as_track(t)).collect();
    let albums: Vec<Value> = list(v, "topAlbums").iter().map(as_track).collect();
    let rows = list(v, "topAlbums").iter().map(|t| row(s(t, "title"), s(t, "artist"), format!("×{}", n(&t["plays"]))));
    let rows = Rc::new(VecModel::from(rows.collect::<Vec<_>>()));
    ALBUMS.with(|t| *t.borrow_mut() = rows.clone());
    r.set_albums(ModelRc::from(rows));
    let peak = list(v, "hours").iter().filter_map(Value::as_u64).max().unwrap_or(0).max(1);
    let hours = list(v, "hours").iter().enumerate().map(|(h, m)| RecapHour {
        part: m.as_u64().unwrap_or(0) as f32 / peak as f32,
        tip: tr("recapHourTip").replace("{hour}", &format!("{h}:00")).replace("{n}", &n(m)).into(),
    });
    r.set_hours(model(hours.collect()));
    covers_for(w, &tracks, &TRACKS);
    covers_for(w, &albums, &ALBUMS);
    ST.with(|st| {
        let mut st = st.borrow_mut();
        (st.tracks, st.albums, st.artists) = (tracks, albums, list(v, "topArtists").to_vec());
    });
    sync_save(w);
    r.set_state(1);
}

fn covers_for(w: &AppWindow, tracks: &[Value], to: &'static std::thread::LocalKey<RefCell<Rc<VecModel<RecapRow>>>>) {
    let px = (40.0 * w.window().scale_factor()).round() as u32;
    let gen = ST.with(|s| s.borrow().gen);
    for (i, t) in tracks.iter().take(SHOWN_TRACKS).enumerate() {
        let url = covers::url(t, Size::Small);
        zp::rt::spawn(async move {
            let bytes = cover_cache::get(covers::cache_px(px), url).await.ok();
            let Some(buf) = zp::rt::heavy(move || covers::fit(&bytes?, px, px, 1.0)).await.ok().flatten() else {
                return;
            };
            let _ = slint::invoke_from_event_loop(move || {
                if ST.with(|s| s.borrow().gen) != gen {
                    return;
                }
                let rows = to.with(|t| t.borrow().clone());
                if let Some(mut row) = rows.row_data(i) {
                    row.cover = Image::from_rgb8(buf);
                    row.has_cover = true;
                    rows.set_row_data(i, row);
                }
            });
        });
    }
}

// playlista YouTube przyjmie tylko filmy YouTube, kolekcja w bibliotece także pliki lokalne
fn to_save() -> Vec<Value> {
    let authed = innertube::native_signed_in();
    let video = |t: &&Value| !authed || crate::playerview::video_id(t["id"].as_str().unwrap_or(""));
    ST.with(|s| s.borrow().tracks.iter().filter(video).cloned().collect())
}

/// Strona wykonawcy albo albumu znana YouTube z utworu `id`. Pliki, stare importy i część teledysków jej nie mają,
/// wtedy otwierają się wyniki szukania.
fn go(id: String, mut page: Value) {
    let key = if page["type"] == "artist" { "artistId" } else { "albumId" };
    let task = crate::playerview::video_id(&id).then(|| zp::rt::spawn(innertube::radio_native(id.clone(), true, None)));
    let from = crate::shell::at();
    let _ = slint::spawn_local(async move {
        let list = match task {
            Some(t) => t.await.ok().and_then(Result::ok).unwrap_or_default(),
            None => Value::Null,
        };
        // na początku radia stoi ten utwór, a zamiast teledysku jego wersja audio
        let tracks = list.as_array().map(Vec::as_slice).unwrap_or(&[]);
        let song = tracks.iter().find(|t| t["id"] == id.as_str()).or(tracks.first()).unwrap_or(&Value::Null);
        // odpowiedź po przejściu gdzie indziej nie zabiera użytkownika z nowej strony
        if crate::shell::at() != from {
            return;
        }
        if !s(song, key).is_empty() {
            page["id"] = song[key].clone();
            if key == "albumId" {
                // wykonawca utworu bywa gościem, więc album podpisze jego strona, a okładki ona nie podaje
                page["artist"] = "".into();
                ["cover", "coverSmall", "coverLarge"].iter().for_each(|k| page[*k] = song[*k].clone());
            }
            return crate::play::item(&page, &[], "", false);
        }
        let query = format!("{} {}", s(&page, "artist"), s(&page, "title"));
        crate::play::open_page(format!("search:{}", query.trim()), None);
    });
}

fn sync_save(w: &AppWindow) {
    let n = to_save().len();
    let r = w.global::<Recap>();
    r.set_save_label(tr("recapSaveTop").replace("{n}", &n.to_string()).into());
    r.set_can_save(n > 0 && !ST.with(|s| s.borrow().busy));
}

fn save(w: &AppWindow) {
    let tracks = to_save();
    if tracks.is_empty() || ST.with(|s| std::mem::replace(&mut s.borrow_mut().busy, true)) {
        return;
    }
    sync_save(w);
    let (period, year) = ST.with(|s| (s.borrow().period, s.borrow().year));
    let period = match year_of(PERIODS[period].0, year) {
        Some(y) => y.to_string(),
        None if period == RANGE => heading(period, year),
        None => tr(PERIODS[period].1),
    };
    let name = tr("recapPlaylistName").replace("{n}", &tracks.len().to_string()).replace("{period}", &period);
    let task = zp::rt::spawn(innertube::save_queue_native(name.clone(), tracks));
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        ST.with(|s| s.borrow_mut().busy = false);
        if let Some(w) = weak.upgrade() {
            sync_save(&w);
        }
        match got {
            Ok(()) => {
                toast::push(&tr("recapSaved").replace("{name}", &name), Tone::Success);
                // bez konta to nowa kolekcja, z kontem nowa playlista w pasku
                crate::library::refresh_shelf();
                crate::sidebar::load_user();
            }
            Err(e) => {
                zp::diag::warn(format!("[app] recap save: {e}"));
                toast::push(&tr("recapSaveFailed"), Tone::Error);
            }
        }
    });
}

/// RecapBanner na Głównej: w grudniu i styczniu, póki słuchacz go nie schowa.
pub fn banner(w: &AppWindow) {
    let lang = innertube::native_lang();
    let task = zp::rt::spawn_blocking(move || {
        let (y, m, _) = zp::today_local().ok()?;
        let (p, year) = banner_of(y, m)?;
        if prefs::value(HIDDEN_KEY).as_deref() == Some(&year.to_string()) {
            return None;
        }
        let (from, to) = bounds(p, y).ok()?;
        // bez rytmu, bo baner go nie pokazuje, a przy starcie na tę samą bazę czekają teksty i kolekcje
        let v = serde_json::to_value(zp::listening_recap(from, to).ok()?).ok()?;
        (v["plays"].as_u64() > Some(0)).then_some((year, v))
    });
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        let got = task.await.ok().flatten();
        let Some(w) = weak.upgrade() else { return };
        let (title, sub) = got.map_or_else(Default::default, |(year, v)| {
            let n = num(v["minutes"].as_u64().unwrap_or(0), &lang);
            let artist = s(&v["topArtists"][0], "name");
            let key = if artist.is_empty() { "recapMin" } else { "recapBannerSub" };
            (tr("recapYour").replace("{year}", &year.to_string()), tr(key).replace("{n}", &n).replace("{artist}", &artist))
        });
        let r = w.global::<Recap>();
        r.set_banner_title(title.into());
        r.set_banner_sub(sub.into());
    });
}

pub fn install(w: &AppWindow) {
    let r = w.global::<Recap>();
    let weak = w.as_weak();
    r.on_pick(move |i| {
        let Some(w) = weak.upgrade() else { return };
        match (i as usize).min(PERIODS.len() - 1) {
            RANGE => crate::rhythm::ask(&w, ST.with(|s| s.borrow().range)),
            i => load(&w, i),
        }
    });
    let weak = w.as_weak();
    r.on_save(move || {
        if let Some(w) = weak.upgrade() {
            save(&w);
        }
    });
    let weak = w.as_weak();
    r.on_copy(move || {
        let Some(w) = weak.upgrade() else { return };
        w.global::<Recap>().set_copying(true);
        let back = w.as_weak();
        let (task, title) = read_again(&w);
        let _ = slint::spawn_local(async move {
            let done = move || {
                if let Some(w) = back.upgrade() {
                    w.global::<Recap>().set_copying(false);
                }
            };
            match task.await.map_err(|e| e.to_string()).and_then(|v| v) {
                Ok(v) => crate::sharecard::copy_recap(&v, &title, done),
                Err(e) => {
                    zp::diag::warn(format!("[app] recap card: {e}"));
                    toast::push(&tr("recapCardFailed"), Tone::Error);
                    done();
                }
            }
        });
    });
    r.on_play(|i| {
        let shown: Vec<Value> = ST.with(|s| s.borrow().tracks.iter().take(SHOWN_TRACKS).cloned().collect());
        if let Some(t) = shown.get(i as usize).filter(|t| !crate::play::first_click(t["id"].as_str().unwrap_or(""))) {
            crate::play::tracks(t, &shown, Some(&tr("recapTopTracks")));
        }
    });
    r.on_artist(|i| {
        let Some(a) = ST.with(|s| s.borrow().artists.get(i as usize).cloned()) else { return };
        go(s(&a, "id"), json!({ "type": "artist", "title": a["name"], "artist": "", "cover": "" }));
    });
    r.on_album(|i| {
        let Some(t) = ST.with(|s| s.borrow().albums.get(i as usize).cloned()) else { return };
        go(s(&t, "id"), json!({ "type": "album", "title": t["title"], "artist": t["artist"], "cover": "" }));
    });
    let weak = w.as_weak();
    r.on_hide_banner(move || {
        let Some(w) = weak.upgrade() else { return };
        w.global::<Recap>().set_banner_title(SharedString::new());
        zp::rt::spawn_blocking(|| {
            if let Some((_, year)) = zp::today_local().ok().and_then(|(y, m, _)| banner_of(y, m)) {
                prefs::put(HIDDEN_KEY, &year.to_string());
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_group_like_intl() {
        let all = |n| ["en", "pl", "de", "es", "fr", "it", "pt-BR"].map(|l| num(n, l));
        assert_eq!(all(1234), ["1,234", "1234", "1.234", "1234", "1\u{202f}234", "1234", "1.234"]);
        assert_eq!(num(12345, "pl"), "12\u{a0}345");
        assert_eq!(num(1_234_567, "es"), "1.234.567");
        assert_eq!(num(999, "en"), "999");
    }

    #[test]
    fn banner_and_years_follow_the_month() {
        assert_eq!(banner_of(2026, 12), Some((Period::Year, 2026)));
        assert_eq!(banner_of(2027, 1), Some((Period::LastYear, 2026)));
        assert_eq!(banner_of(2026, 11), None);
        assert_eq!(PERIODS.map(|p| year_of(p.0, 2026)), [Some(2026), None, Some(2025), None, None]);
        assert_eq!(ymd("2026-12-05"), Some((2026, 12, 5)));
    }
}
