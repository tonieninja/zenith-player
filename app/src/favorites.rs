// Ulubione: lista w favorites.json, serce utworu i polubienie na koncie.
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Hearts, Playing};
use serde_json::Value;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::collections::HashSet;
use std::hash::{BuildHasher, RandomState};
use std::sync::{LazyLock, Mutex};
use zenith_player_lib as zp;

const MAX: usize = zp::prefs::FAVORITES_MAX_TRACKS;

#[derive(Default)]
struct St {
    list: Vec<Value>,
    // przed odczytem z dysku zapis skasowałby ulubione, więc serce czeka
    loaded: bool,
    track: Value,
    // bieżący utwór polubiony na koncie, a nie na liście z dysku
    account: bool,
    // kciuk w dół dla bieżącego utworu, z konta albo dany przed chwilą
    down: bool,
    // oceny w dół z bazy i z konta dla wtyczki skip-disliked
    disliked: HashSet<String>,
    skips: u32,
    gen: u64,
}

impl St {
    fn has(&self, id: &str) -> bool {
        self.list.iter().any(|t| t["id"].as_str() == Some(id))
    }

    fn id(&self) -> &str {
        self.track["id"].as_str().unwrap_or("")
    }
}

/// Skróty id utworów z sercem: wiersze pytają o nie przy rysowaniu, a lista ma do kilku tysięcy pozycji.
#[derive(Default)]
struct Marks {
    hash: RandomState,
    // lista z dysku i pobrane polubione konta
    lists: HashSet<u64>,
    // podane przez YouTube przy wierszach stron
    pages: HashSet<u64>,
    // zdjęte tutaj; strona zapamiętana wcześniej wciąż mówi, że serce jest
    off: HashSet<u64>,
}

impl Marks {
    fn has(&self, id: &str) -> bool {
        let k = self.hash.hash_one(id);
        self.lists.contains(&k) || self.pages.contains(&k)
    }

    fn see(&mut self, t: &Value) -> bool {
        let k = self.hash.hash_one(t["id"].as_str().unwrap_or(""));
        match t["liked"] == true && !self.off.contains(&k) {
            true => self.pages.insert(k),
            false => self.pages.remove(&k),
        }
    }

    fn drop(&mut self, id: &str) {
        let k = self.hash.hash_one(id);
        self.pages.remove(&k);
        self.off.insert(k);
    }
}

static MARKS: LazyLock<Mutex<Marks>> = LazyLock::new(Mutex::default);

fn marks<R>(f: impl FnOnce(&mut Marks) -> R) -> R {
    f(&mut MARKS.lock().unwrap_or_else(|e| e.into_inner()))
}

fn redraw(w: &AppWindow) {
    let h = w.global::<Hearts>();
    h.set_rev(h.get_rev() + 1);
}

/// Serca z konta przy wierszach wczytanej strony; z dowolnego wątku, zanim wiersze trafią do okna.
pub fn seen(tracks: &[Value]) {
    if marks(|m| tracks.iter().filter(|t| m.see(t)).count()) > 0 {
        let _ = slint::invoke_from_event_loop(|| with_window(redraw));
    }
}

pub fn seen_liked(id: &str) -> bool {
    marks(|m| m.pages.contains(&m.hash.hash_one(id)))
}

pub fn dropped(ids: &[String]) {
    marks(|m| ids.iter().for_each(|id| m.drop(id)));
}

/// Inne konto: serca z poprzedniego nic już nie znaczą.
pub fn forget() {
    marks(|m| (m.pages, m.off) = Default::default());
    marked(&[]);
}

/// Układa serca od nowa z listy i z polubionych konta.
pub fn marked(account: &[Value]) {
    let ids: Vec<String> = ST.with(|s| {
        let s = s.borrow();
        s.list.iter().chain(account).filter_map(|t| Some(t["id"].as_str()?.to_string())).collect()
    });
    marks(|m| m.lists = ids.iter().map(|id| m.hash.hash_one(id.as_str())).collect());
    with_window(redraw);
}

thread_local! {
    static ST: Box<RefCell<St>> = Box::default();
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn show(w: &AppWindow) {
    let (id, on) = ST.with(|s| {
        let s = s.borrow();
        (s.id().to_string(), !s.id().is_empty() && (s.account || s.has(s.id())))
    });
    w.global::<Playing>().set_saved(on);
    w.global::<crate::ui::Now>().set_saved(on);
    // telefon z pilotem pokazuje to samo serce
    zp::remote_liked(&id, on);
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|x| *x.borrow_mut() = w.as_weak());
    w.global::<Hearts>().on_has(|id, _| marks(|m| m.has(&id)));
    w.global::<Hearts>().on_foreign(|id| zp::spotify_catalog::is_id(&id));
    read();
}

fn read() {
    zp::rt::spawn(async {
        let got = zp::rt::spawn_blocking(zp::prefs::favorites_read).await;
        let Ok(Ok(got)) = got else {
            // bez listy z dysku `loaded` zostaje false: zapis skasowałby wszystkie ulubione
            let _ = slint::invoke_from_event_loop(|| {
                let again = |_: &AppWindow| read();
                toast::push_action(&tr("favsBlocked"), Tone::Error, 20_000, &tr("retry"), again);
            });
            return;
        };
        let list: Vec<Value> = serde_json::from_str(&got.body).unwrap_or_default();
        let down = zp::rt::spawn_blocking(zp::db_disliked)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        let _ = slint::invoke_from_event_loop(move || {
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.list = list;
                s.disliked.extend(down);
                s.loaded = true;
            });
            with_window(show);
            crate::library::favorites_changed();
            if got.damaged {
                toast::push_for(&tr("favsRepaired"), Tone::Error, 15_000);
            }
        });
    });
}

/// Nowy utwór: serce z listy od razu, z konta po odpowiedzi YouTube.
pub fn on_track(w: &AppWindow, track: &Value) {
    let (id, gen) = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.track = track.clone();
        s.account = false;
        s.down = false;
        s.gen += 1;
        (s.id().to_string(), s.gen)
    });
    show(w);
    skip_if_disliked(&id);
    zp::rt::spawn(async move {
        let status = zp::innertube::like_status_native(id.clone()).await;
        if !matches!(status, Some("LIKE" | "DISLIKE")) {
            return;
        }
        let _ = slint::invoke_from_event_loop(move || {
            let fresh = ST.with(|s| {
                let mut s = s.borrow_mut();
                if s.gen == gen {
                    s.account = status == Some("LIKE");
                    s.down = status == Some("DISLIKE");
                }
                s.gen == gen
            });
            if !fresh {
                return;
            }
            with_window(show);
            seen(&[serde_json::json!({ "id": id, "liked": status == Some("LIKE") })]);
            // kciuk w dół dany na koncie poza Zenithem baza zna dopiero z tej odpowiedzi
            if status == Some("DISLIKE") {
                ST.with(|s| s.borrow_mut().disliked.insert(id.clone()));
                skip_if_disliked(&id);
            }
        });
    });
}

// kolejka z samymi ocenionymi w dół nie może przewijać się bez końca
const MAX_SKIPS: u32 = 10;

/// Utwór oceniony w dół od razu przechodzi do następnego, gdy wtyczka jest włączona.
fn skip_if_disliked(id: &str) {
    if !crate::settings::plugin_on("skip-disliked") {
        return;
    }
    let skip = ST.with(|s| {
        let mut s = s.borrow_mut();
        if !s.disliked.contains(id) {
            s.skips = 0;
            return false;
        }
        s.skips += 1;
        s.skips <= MAX_SKIPS
    });
    if skip {
        zp::tray_action("next");
    }
}

/// Shift+L, zasobnik i pilot; kciuk w dół zdejmuje też serce.
pub fn toggle_dislike() {
    toggle_dislike_of(None);
}

/// Serce i kciuk dla utworu z menu utworu: grający ma też ocenę z konta, inne tylko tę z tego komputera.
pub fn rating(id: &str) -> (bool, bool) {
    ST.with(|s| {
        let s = s.borrow();
        let cur = !id.is_empty() && id == s.id();
        let liked = s.has(id) || (cur && s.account) || crate::library::liked_on_account(id);
        (liked, s.disliked.contains(id) || (cur && s.down))
    })
}

/// `None` to grający utwór.
pub fn toggle_dislike_of(pick: Option<&Value>) {
    let picked = ST.with(|s| {
        let mut s = s.borrow_mut();
        let track = pick.cloned().unwrap_or_else(|| s.track.clone());
        let id = track["id"].as_str().unwrap_or("").to_string();
        if id.is_empty() || !s.loaded {
            return None;
        }
        let cur = id == s.id();
        let down = !(s.disliked.contains(&id) || (cur && s.down));
        let liked = s.has(&id) || (cur && s.account) || crate::library::liked_on_account(&id);
        let mine = s.list.iter().enumerate().filter(|(_, t)| t["id"].as_str() == Some(&id));
        let places: Vec<_> = mine.map(|(i, t)| (i, t.clone())).collect();
        if cur {
            s.down = down;
            s.account = false;
        }
        if down {
            s.disliked.insert(id.clone());
        } else {
            s.disliked.remove(&id);
        }
        let had = s.has(&id);
        s.list.retain(|t| t["id"].as_str() != Some(&id));
        let body = had
            .then(|| serde_json::to_string(&s.list[..s.list.len().min(MAX)]).unwrap_or_default());
        let text = |k: &str| track[k].as_str().unwrap_or("").to_string();
        let (title, artist) = (text("title"), text("artist"));
        Some((id, down, title, artist, body, cur, track, liked.then_some(places)))
    });
    let Some((id, down, title, artist, body, cur, track, heart)) = picked else {
        return;
    };
    with_window(show);
    if down {
        crate::library::drop_likes(std::slice::from_ref(&id));
        crate::autodl::unliked(std::slice::from_ref(&id));
        crate::autodl::soon();
    }
    crate::library::favorites_changed();
    if down {
        // utwór od razu przeskakuje, więc drugie Shift+L oceniłoby już następny
        toast::push_action(&tr("disliked"), Tone::Success, 6000, &tr("undo"), move |_| {
            if !rating(track["id"].as_str().unwrap_or("")).1 {
                return;
            }
            match &heart {
                Some(places) => drop(relike(std::slice::from_ref(&track), places)),
                None => toggle_dislike_of(Some(&track)),
            }
        });
    } else {
        toast::push_for(&tr("dislikeRemoved"), Tone::Success, 1800);
    }
    let rid = id.clone();
    zp::rt::spawn_blocking(move || {
        if let Err(e) = zp::db_rate(rid, if down { -1 } else { 0 }, title, artist) {
            zp::diag::warn(format!("[app] rating: {e}"));
        }
    });
    if let Some(body) = body {
        save(body);
    }
    let status = if down { "DISLIKE" } else { "INDIFFERENT" };
    let sync = zp::innertube::rate_status_native(id.clone(), status);
    zp::rt::spawn(async move {
        let Err(e) = sync.await else {
            return;
        };
        zp::diag::warn(format!("[app] dislike on the account: {e}"));
        let key = if e.contains("session expired") {
            "sessionExpired"
        } else {
            "dislikeSyncFailed"
        };
        let _ = slint::invoke_from_event_loop(move || toast::push(&tr(key), Tone::Error));
    });
    // kciuk w dół dla utworu z listy nie przeskakuje tego, który właśnie gra
    if down && cur {
        ST.with(|s| s.borrow_mut().skips = 0);
        skip_if_disliked(&id);
    }
}

/// Tylko pola, które lista ulubionych pokazuje.
fn entry(t: &Value) -> Value {
    let mut o = serde_json::Map::new();
    o.insert("type".into(), "track".into());
    let keys = [
        "id",
        "title",
        "artist",
        "cover",
        "coverSmall",
        "coverLarge",
        "artistId",
        "albumId",
        "album",
        "explicit",
        "durationSec",
    ];
    for k in keys {
        if let Some(v) = t.get(k).filter(|v| !v.is_null()) {
            o.insert(k.into(), v.clone());
        }
    }
    Value::Object(o)
}

/// Treść idzie do kolejki zapisu już w wątku okna; z puli starsza lista potrafiła nadpisać nowszą.
fn save(body: String) {
    let saved = zp::prefs::favorites_save_later(body);
    zp::rt::spawn(async move {
        if saved.await.is_err() {
            let _ = slint::invoke_from_event_loop(|| toast::push(&tr("pmSaveFailed"), Tone::Error));
        }
    });
}

/// Serce w odtwarzaczu, zasobnik, skrót globalny, `--like` i pilot.
pub fn toggle() {
    toggle_of(None);
}

/// Serce z menu utworu: `None` to grający utwór.
pub fn toggle_of(pick: Option<&Value>) {
    let picked = ST.with(|s| {
        let mut s = s.borrow_mut();
        let track = pick.cloned().unwrap_or_else(|| s.track.clone());
        let id = track["id"].as_str().unwrap_or("").to_string();
        if id.is_empty() || !s.loaded {
            return None;
        }
        let cur = id == s.id();
        let was = s.has(&id) || crate::library::liked_on_account(&id);
        let like = !((cur && s.account) || was);
        if cur {
            s.account = false;
        }
        if like {
            if cur {
                s.down = false;
            }
            s.disliked.remove(&id);
        }
        let mine = s.list.iter().enumerate().filter(|(_, t)| t["id"].as_str() == Some(&id));
        let places: Vec<_> = mine.map(|(i, t)| (i, t.clone())).collect();
        let note = if like {
            let full = s.list.len() >= MAX;
            let e = entry(&track);
            s.list.insert(0, e);
            s.list.truncate(MAX);
            Some(if full { "favsFull" } else { "addedToFavs" })
        } else if was {
            s.list.retain(|t| t["id"].as_str() != Some(&id));
            Some("removedFromFavs")
        } else {
            None
        };
        let body = note.map(|_| serde_json::to_string(&s.list).unwrap_or_default());
        let text = |k: &str| track[k].as_str().unwrap_or("").to_string();
        let (title, artist) = (text("title"), text("artist"));
        Some((id, like, title, artist, note, body, track, places))
    });
    let Some((id, like, title, artist, note, body, track, places)) = picked else {
        return;
    };
    with_window(show);
    if !like {
        crate::library::drop_likes(std::slice::from_ref(&id));
        crate::autodl::unliked(std::slice::from_ref(&id));
    }
    crate::library::favorites_changed();
    crate::autodl::soon();
    match note {
        Some(k) if like => toast::push_for(&tr(k), Tone::Success, 1800),
        Some(k) => toast::push_action(&tr(k), Tone::Success, 6000, &tr("undo"), move |_| {
            relike(std::slice::from_ref(&track), &places);
        }),
        None => {}
    }
    let rating = i32::from(like);
    let (rid, title, artist) = (id.clone(), title, artist);
    zp::rt::spawn_blocking(move || {
        if let Err(e) = zp::db_rate(rid, rating, title, artist) {
            zp::diag::warn(format!("[app] rating: {e}"));
        }
    });
    if let Some(body) = body {
        save(body);
    }
    let sync = zp::innertube::rate_native(id, like);
    zp::rt::spawn(async move {
        let Err(e) = sync.await else {
            return;
        };
        zp::diag::warn(format!("[app] like on the account: {e}"));
        let key = if e.contains("session expired") {
            "sessionExpired"
        } else {
            "likeSyncFailed"
        };
        let _ = slint::invoke_from_event_loop(move || toast::push(&tr(key), Tone::Error));
    });
}

/// Przeniesione polubione na początek listy, bez powtórek (przenoszenie bez konta).
pub fn merge(tracks: &[Value]) {
    let body = ST.with(|s| {
        let mut s = s.borrow_mut();
        if !s.loaded {
            return None;
        }
        let mut seen = HashSet::new();
        let fresh: Vec<Value> = tracks.iter().map(entry).collect();
        let all = std::mem::take(&mut s.list);
        s.list = fresh
            .into_iter()
            .chain(all)
            .filter(|t| t["id"].as_str().is_some_and(|id| !id.is_empty() && seen.insert(id.to_string())))
            .collect();
        // plik z dłuższą listą następny start uznałby za uszkodzony
        let full = s.list.len() > MAX;
        s.list.truncate(MAX);
        Some((serde_json::to_string(&s.list).unwrap_or_default(), full))
    });
    with_window(show);
    crate::library::favorites_changed();
    let Some((body, full)) = body else { return };
    if full {
        toast::push(&tr("favsFull"), Tone::Info);
    }
    save(body);
}

/// Zmiany z drugiego komputera: konto już je zna, bo tamten komputer je tam wysłał.
pub fn synced(items: Vec<zp::sync::Item>) {
    if !ST.with(|s| s.borrow().loaded) {
        return slint::Timer::single_shot(std::time::Duration::from_secs(5), || synced(items));
    }
    let (favs, eps): (Vec<_>, Vec<_>) = items.into_iter().partition(|i| i.0 == "fav");
    crate::episode::synced(eps);
    let (body, done) = ST.with(|s| {
        let mut s = s.borrow_mut();
        let done = blend(&mut s.list, favs);
        let body = (!done.is_empty()).then(|| serde_json::to_string(&s.list).unwrap_or_default());
        (body, done)
    });
    if let Some(body) = body {
        let saved = zp::prefs::favorites_save_later(body);
        zp::rt::spawn(async move {
            // spis dopiero po zapisie, inaczej brak w pliku wyglądałby na usunięcie zrobione tutaj
            if saved.await.is_ok() {
                let _ = zp::rt::spawn_blocking(move || zp::sync::recorded(done)).await;
            }
        });
        with_window(show);
        crate::library::mark_hearts();
    }
    zp::rt::spawn_blocking(|| {
        let down = zp::db_disliked().unwrap_or_default();
        let _ = slint::invoke_from_event_loop(move || {
            ST.with(|s| s.borrow_mut().disliked = down.into_iter().collect());
        });
    });
    crate::library::refresh_shelf();
    crate::library::reload();
}

/// Oddaje te zmiany, które weszły na listę; pełna lista nie przyjmuje nowych.
fn blend(list: &mut Vec<Value>, items: Vec<zp::sync::Item>) -> Vec<zp::sync::Item> {
    let mut done = Vec::new();
    for i in items {
        let at = list.iter().position(|t| t["id"] == i.1.as_str());
        match (at, i.3) {
            (Some(at), true) => {
                list.remove(at);
            }
            (None, false) if list.len() >= MAX => continue,
            // polubione przed połączeniem komputerów idą za tutejsze, nowsze na początek
            (None, false) if i.2 <= zp::sync::BEFORE => list.push(entry(&i.4)),
            (None, false) => list.insert(0, entry(&i.4)),
            _ => {}
        }
        done.push(i);
    }
    done
}

/// Ulubione zapisane na tym komputerze, od ostatnio dodanego.
pub fn list() -> Vec<Value> {
    ST.with(|s| s.borrow().list.clone())
}

/// Serce dla zaznaczonych: jeden zapis listy; oddaje te, które go wcześniej nie miały.
pub fn like(tracks: &[Value]) -> Vec<Value> {
    relike(tracks, &[])
}

/// „Cofnij” po `unlike`: wpisy z `places` wracają na swoje miejsca, reszta staje na początku listy.
pub fn relike(tracks: &[Value], places: &[(usize, Value)]) -> Vec<Value> {
    let id = |t: &Value| t["id"].as_str().unwrap_or("").to_string();
    let mut seen = HashSet::new();
    let fresh: Vec<Value> =
        tracks.iter().filter(|t| !rating(&id(t)).0 && seen.insert(id(t))).cloned().collect();
    let done = ST.with(|s| {
        let s = &mut *s.borrow_mut();
        if !s.loaded || fresh.is_empty() {
            return None;
        }
        for t in &fresh {
            s.disliked.remove(&id(t));
            s.down &= id(t) != s.id();
        }
        restore(&mut s.list, &fresh, places);
        let full = s.list.len() > MAX;
        s.list.truncate(MAX);
        Some((serde_json::to_string(&s.list).unwrap_or_default(), full))
    });
    let Some((body, full)) = done else { return Vec::new() };
    if full {
        toast::push(&tr("favsFull"), Tone::Info);
    }
    with_window(show);
    crate::library::favorites_changed();
    crate::autodl::soon();
    rate_all(&fresh, true, Some(body));
    fresh
}

fn restore(list: &mut Vec<Value>, fresh: &[Value], places: &[(usize, Value)]) {
    fn ids<'a>(l: impl Iterator<Item = &'a Value>) -> HashSet<&'a str> {
        l.filter_map(|t| t["id"].as_str()).collect()
    }
    let (want, placed) = (ids(fresh.iter()), ids(places.iter().map(|p| &p.1)));
    let mut have: HashSet<String> = ids(list.iter()).into_iter().map(str::to_string).collect();
    // rosnąco, więc każdy wcześniejszy powrót przesuwa następne na ich dawne numery
    for (at, p) in places {
        let id = p["id"].as_str().unwrap_or("");
        if want.contains(id) && have.insert(id.to_string()) {
            list.insert((*at).min(list.len()), p.clone());
        }
    }
    let new = fresh.iter().filter(|t| !placed.contains(t["id"].as_str().unwrap_or("")));
    list.splice(0..0, new.map(entry));
}

/// Zaznaczone tracą serce: jeden zapis listy, oceny na koncie po kolei. Oddaje zdjęte wpisy z miejscami.
pub fn unlike(tracks: &[Value]) -> Vec<(usize, Value)> {
    let ids: Vec<String> = tracks
        .iter()
        .filter_map(|t| t["id"].as_str().map(str::to_string))
        .collect();
    let (body, gone) = ST.with(|s| {
        let mut s = s.borrow_mut();
        if !s.loaded {
            return (None, Vec::new());
        }
        let all = std::mem::take(&mut s.list).into_iter().enumerate();
        let (gone, kept): (Vec<_>, Vec<_>) =
            all.partition(|(_, t)| ids.iter().any(|id| t["id"].as_str() == Some(id)));
        s.list = kept.into_iter().map(|(_, t)| t).collect();
        if ids.iter().any(|id| id == s.id()) {
            s.account = false;
        }
        let body = (!gone.is_empty())
            .then(|| serde_json::to_string(&s.list[..s.list.len().min(MAX)]).unwrap_or_default());
        (body, gone)
    });
    with_window(show);
    // bez tego serce z konta zostaje w widoku, a „Cofnij” uznaje utwór za wciąż polubiony
    crate::library::drop_likes(&ids);
    crate::library::favorites_changed();
    crate::autodl::unliked(&ids);
    crate::autodl::soon();
    rate_all(tracks, false, body);
    gone
}

/// Oceny wielu utworów: baza i `body` listy ulubionych od razu, konto po kolei.
fn rate_all(tracks: &[Value], like: bool, body: Option<String>) {
    let rated: Vec<(String, String, String)> = tracks
        .iter()
        .map(|t| {
            let f = |k: &str| t[k].as_str().unwrap_or("").to_string();
            (f("id"), f("title"), f("artist"))
        })
        .collect();
    let ids: Vec<String> = rated.iter().map(|r| r.0.clone()).collect();
    if let Some(body) = body {
        save(body);
    }
    zp::rt::spawn_blocking(move || {
        for (id, title, artist) in rated {
            if let Err(e) = zp::db_rate(id, i32::from(like), title, artist) {
                zp::diag::warn(format!("[app] rating: {e}"));
            }
        }
    });
    // setki ocen naraz YouTube odrzuca, więc idą jedna po drugiej
    zp::rt::spawn(async move {
        for id in ids {
            if let Err(e) = zp::innertube::rate_native(id, like).await {
                zp::diag::warn(format!("[app] like on the account: {e}"));
                let key = if e.contains("session expired") {
                    "sessionExpired"
                } else {
                    "likeSyncFailed"
                };
                let _ = slint::invoke_from_event_loop(move || toast::push(&tr(key), Tone::Error));
                return;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heart_taken_off_here_beats_an_older_page() {
        let row = |liked: bool| serde_json::json!({ "id": "a", "liked": liked });
        let mut m = Marks::default();
        assert!(m.see(&row(true)) && m.has("a"));
        // drugi raz to samo nie odświeża wierszy
        assert!(!m.see(&row(true)));
        m.drop("a");
        assert!(!m.has("a") && !m.see(&row(true)) && !m.has("a"));
        m.lists.insert(m.hash.hash_one("a"));
        assert!(m.has("a"));
    }

    #[test]
    fn another_computer_adds_and_removes_favorites() {
        let song = |id: &str| serde_json::json!({ "id": id, "title": id });
        let item = |id: &str, t: i64, dead: bool| -> zp::sync::Item {
            ("fav".into(), id.into(), t, dead, song(id))
        };
        let mut list = vec![song("a"), song("b")];
        let news = vec![item("a", 9, true), item("old", 1, false), item("new", 9, false), item("b", 9, false)];
        assert_eq!(blend(&mut list, news).len(), 4);
        let ids: Vec<&str> = list.iter().filter_map(|t| t["id"].as_str()).collect();
        assert_eq!(ids, ["new", "b", "old"]);
        let mut full = vec![song("x"); MAX];
        assert!(blend(&mut full, vec![item("new", 9, false)]).is_empty());
    }

    #[test]
    fn undo_puts_favorites_back_in_place() {
        let songs = |s: &str| -> Vec<Value> { s.chars().map(|c| serde_json::json!({ "id": c.to_string() })).collect() };
        let ids = |l: &[Value]| l.iter().filter_map(|t| t["id"].as_str()).collect::<String>();
        let places = [(1, songs("b").remove(0)), (3, songs("d").remove(0))];
        let mut list = songs("ace");
        restore(&mut list, &songs("db"), &places);
        assert_eq!(ids(&list), "abcde");
        // „x” był polubiony tylko na koncie, a „b” ma już serce z powrotem
        let mut list = songs("bac");
        restore(&mut list, &songs("xd"), &places);
        assert_eq!(ids(&list), "xbacd");
    }

    #[test]
    fn entry_keeps_only_list_fields() {
        let t = serde_json::json!({ "id": "a", "title": "T", "album": null, "durationSec": 3, "explicit": true });
        let e = entry(&t);
        assert_eq!(e["type"], "track");
        assert_eq!(e["explicit"], true);
        assert_eq!(e["durationSec"], 3);
        assert!(e.get("album").is_none());
    }
}
