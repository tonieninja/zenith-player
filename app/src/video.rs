// Teledysk idzie za zegarem dźwięku, a animowana okładka to 8 s w pętli na własnym zegarze.
// Na Windows dekoduje Media Foundation do warstwy DWM nad okładką, dalej OpenH264 (video_soft.rs).
use crate::ui::{AppWindow, Nav, Playing};
use serde_json::Value;
use slint::ComponentHandle;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use zenith_player_lib::native_audio as na;
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp};

const HEIGHTS: [u32; 6] = [240, 360, 480, 720, 1080, 1440];
// 360p, bo wyższy obraz dekoduje procesor i bierze dużo więcej pamięci; kto chce, zmienia w ustawieniach
pub const TOP_KEY: &str = "zenith_video_height";
pub const TOP: &str = "360";
const LOOP_S: f64 = 8.0;

/// Najczęściej odtwarzany moment. Początek i koniec filmu to zwykle napisy, więc odpadają.
pub fn loop_start(heat: &[(f64, f64)], d: f64) -> f64 {
    let from = (d * 0.1).min(12.0);
    let to = (d - 12.0 - LOOP_S).max(from);
    let best = heat.iter().filter(|(t, _)| (from..=to).contains(t)).rev().max_by(|a, b| a.1.total_cmp(&b.1));
    best.map_or(to.min(d * 0.35), |b| b.0)
}

const SWAP: &str = "zenith_video_song";

#[derive(Default)]
pub(crate) struct St {
    // id utworu, dla którego ręcznie wybrano wideo, dopóki obraz się nie pokaże
    wanted: String,
    // utwór bez ruchomego obrazu i podmiana piosenka → teledysk do cofnięcia przy „Audio”
    no_picture: String,
    swap: Option<(String, Value)>,
    // id, o które już zapytano silnik (z „~” dla pętli); puste po zmianie utworu
    asked: String,
    // utwór, dla którego nie ma ani ruchomego obrazu, ani teledysku na pętlę
    no_loop: String,
    shown: bool,
    // x, y, szerokość, wysokość i promień rogów okładki w px logicznych
    pub(crate) area: [f32; 5],
    gen: u64,
    // pobrany teledysk bieżącego utworu; powrót do widoku nie pobiera go drugi raz
    file: Option<(String, PathBuf)>,
    // najczęściej odtwarzane chwile filmu z pętli
    heat: Vec<(f64, f64)>,
    // wysokość pobieranego albo pobranego obrazu; tryb kinowy pobiera lepszy
    height: u32,
    // film, którego lepszy obraz się nie odtworzył; dla niego zostaje 360p
    low: String,
}

thread_local! {
    pub(crate) static ST: Box<RefCell<St>> = Box::default();
    static MAIN: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    // Media Foundation trzyma plik bez FILE_SHARE_DELETE, póki dekoder się nie zamknie
    static TRASH: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

fn discard(path: PathBuf) {
    if std::fs::remove_file(&path).is_err() && path.exists() {
        TRASH.with(|t| t.borrow_mut().push(path));
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

pub(crate) fn window() -> Option<AppWindow> {
    MAIN.with(|m| m.borrow().upgrade())
}

fn top_height() -> u32 {
    zp::prefs::value(TOP_KEY).and_then(|v| v.parse().ok()).filter(|h| HEIGHTS.contains(h)).unwrap_or(360)
}

fn plugin_on() -> bool {
    crate::settings::plugin_on("music-video")
}

// „Plakat” zostaje bez pętli, bo warstwa nad oknem zakryłaby opis na okładce; poprawić kopią pikseli z cinema.rs
fn loop_on() -> bool {
    !plugin_on() && crate::settings::plugin_on("animated-cover") && crate::playerview::layout() != "poster"
}

/// Najmniejsza jakość, która wypełni obraz tej wysokości; 10% braku oko nie zauważy.
pub fn video_height(px: f64) -> u32 {
    HEIGHTS.iter().copied().find(|h| *h as f64 >= px * 0.9).unwrap_or(HEIGHTS[HEIGHTS.len() - 1])
}

// prywatny katalog podręczny aplikacji: we wspólnym /tmp ktoś inny mógłby podłożyć dowiązanie pod tę nazwę
fn video_dir() -> PathBuf {
    zp::host::cache_dir().map_or_else(|_| std::env::temp_dir(), |d| d.join("video"))
}

fn temp_path(gen: u64) -> PathBuf {
    video_dir().join(format!("zenith-video-{}-{gen}.mp4", std::process::id()))
}

pub fn install(w: &AppWindow) {
    MAIN.with(|m| *m.borrow_mut() = w.as_weak());
    // pliki po awarii albo zabiciu procesu
    let _ = std::fs::create_dir_all(video_dir());
    if let Ok(dir) = std::fs::read_dir(video_dir()) {
        for e in dir.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("zenith-video-")) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let p = w.global::<Playing>();
    p.on_video_area(|x, y, wd, h, r| {
        ST.with(|s| s.borrow_mut().area = [x, y, wd, h, r]);
        imp::place();
    });
}

/// Warstwa teledysku stoi w px ekranu, więc na monitorze o innym skalowaniu trzeba ją ustawić od nowa.
pub fn place() {
    imp::place();
}

fn track() -> Value {
    headless::current_track()
}

/// Przełącznik „Audio | Wideo”.
pub fn choose(video: bool) {
    let cur = track();
    let id = cur["id"].as_str().unwrap_or("").to_string();
    if id.is_empty() {
        return;
    }
    if video {
        if ST.with(|s| plugin_on() && s.borrow().shown || s.borrow().wanted == id) {
            return;
        }
        if !plugin_on() {
            crate::settings::set_plugin_on("music-video", true);
        }
        let no_pic = ST.with(|s| {
            let mut s = s.borrow_mut();
            s.wanted = id.clone();
            // po nieudanym pobraniu ten klik ma spróbować jeszcze raz
            s.asked.clear();
            s.no_picture == id
        });
        if no_pic {
            find_twin(cur);
        }
    } else {
        crate::settings::set_plugin_on("music-video", false);
        let back = ST.with(|s| {
            let mut s = s.borrow_mut();
            s.wanted.clear();
            s.swap.take()
        });
        // po restarcie kolejka ma już teledysk, a piosenkę pamięta tylko zapis
        let back = back.or_else(|| serde_json::from_str(&zp::prefs::value(SWAP)?).ok());
        if let Some((_, song)) = back.filter(|(v, _)| *v == id) {
            swap_version(song);
        }
    }
    sync();
}

/// Teledysk ma zwykle własny wstęp, więc miejsce przenosi się tylko przy tej samej długości.
fn swap_version(to: Value) {
    let snap = headless::shown_snapshot();
    // na pauzie nie ma wczytanego źródła, więc długość i miejsce zna tylko kolejka
    let d = snap.d.or_else(|| track()["durationSec"].as_f64()).unwrap_or(0.0);
    let same = to["durationSec"].as_f64().is_some_and(|x| (x - d).abs() <= 3.0);
    headless::swap_current(to, if same { headless::shown_position(&snap) } else { 0.0 });
}

fn find_twin(song: Value) {
    let s = |k: &str| song[k].as_str().unwrap_or("").to_string();
    let (id, title, artist) = (s("id"), s("title"), s("artist"));
    let task = zp::rt::spawn(zp::innertube::video_twin_native(id.clone(), title, artist));
    let _ = slint::spawn_local(async move {
        let got = task.await.ok().and_then(Result::ok).flatten();
        // w trakcie szukania mógł zmienić się utwór albo wybór na „Audio”
        if track()["id"].as_str() != Some(id.as_str()) || ST.with(|s| s.borrow().wanted != id) {
            return;
        }
        let Some(video) = got else {
            ST.with(|s| s.borrow_mut().wanted.clear());
            crate::toast::push(&tr("noMusicVideo"), crate::toast::Tone::Info);
            sync();
            return;
        };
        let vid = video["id"].as_str().unwrap_or("").to_string();
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.swap = Some((vid.clone(), song.clone()));
            s.wanted.clone_from(&vid);
        });
        zp::prefs::put_later(SWAP, serde_json::json!([vid, song]).to_string());
        swap_version(video);
    });
}

/// Film bez ruchomego obrazu; ręcznie wybrane wideo szuka teledysku tej piosenki.
fn no_picture(id: &str) {
    let cur = track();
    let wanted = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.no_picture = id.to_string();
        s.wanted == id
    });
    if cur["id"].as_str() != Some(id) || !wanted {
        return;
    }
    // znaleziony film też bywa nieruchomą okładką; drugie szukanie kręciłoby się w kółko
    let found_before = ST.with(|s| s.borrow().swap.as_ref().is_some_and(|(v, _)| v == id));
    if found_before {
        ST.with(|s| s.borrow_mut().wanted.clear());
        crate::toast::push(&tr("noMusicVideo"), crate::toast::Tone::Info);
    } else {
        find_twin(cur);
    }
}

/// Obraz samego utworu, a gdy to samo zdjęcie, jego teledysku; None to utwór bez pętli.
async fn find_loop(song: Value, height: u32, path: PathBuf) -> Result<Option<Vec<(f64, f64)>>, String> {
    let s = |k: &str| song[k].as_str().unwrap_or("").to_string();
    let mut id = s("id");
    if !zp::stream::zvideo_file(id.clone(), height, true, path.clone()).await? {
        let twin = zp::innertube::video_twin_native(id, s("title"), s("artist")).await?;
        let Some(vid) = twin.as_ref().and_then(|t| t["id"].as_str()) else { return Ok(None) };
        id = vid.to_string();
        if !zp::stream::zvideo_file(id.clone(), height, true, path).await? {
            return Ok(None);
        }
    }
    Ok(Some(zp::marks::track_marks(id).await.map(|m| m.heat).unwrap_or_default()))
}

fn none(key: &str) {
    match key.strip_prefix('~') {
        Some(id) => ST.with(|s| s.borrow_mut().no_loop = id.to_string()),
        None => no_picture(key),
    }
}

fn set_shown(on: bool) {
    let changed = ST.with(|s| std::mem::replace(&mut s.borrow_mut().shown, on) != on);
    if changed {
        paint();
        // warstwa filmu pojawia się przez 0,4 s, a do tego czasu okładka ma być pod nią widoczna
        let settle = Duration::from_millis(if on { 420 } else { 0 });
        slint::Timer::single_shot(settle, || {
            let shown = ST.with(|s| s.borrow().shown);
            if let Some(w) = window() {
                w.global::<Playing>().set_covered(shown);
            }
        });
    }
}

fn paint() {
    let Some(w) = window() else { return };
    let p = w.global::<Playing>();
    let id = track()["id"].as_str().unwrap_or("").to_string();
    let (shown, wanted) = ST.with(|s| (s.borrow().shown, s.borrow().wanted == id && !id.is_empty()));
    let on = plugin_on();
    p.set_video_shown(on && shown);
    p.set_video_mode(on && (shown || wanted));
    p.set_cover_loop(loop_on() && ST.with(|s| s.borrow().asked.starts_with('~')));
}

/// Wołane z zegara paska: decyduje, czy obraz ma być; tempo klatek prowadzi wątek dekodera.
pub fn sync() {
    let Some(w) = window() else { return };
    TRASH.with(|t| t.borrow_mut().retain(|p| std::fs::remove_file(p).is_err() && p.exists()));
    let cur = track();
    let id = cur["id"].as_str().unwrap_or("").to_string();
    let snap = headless::shown_snapshot();
    let on_player = w.global::<Nav>().get_tab() == "player";
    let casting = zp::cast_live().is_some();
    let looping = loop_on();
    let key = if looping { format!("~{id}") } else { id.clone() };
    let want = (looping || plugin_on())
        && crate::playerview::video_id(&id)
        && on_player
        && crate::engine::visible()
        && !casting;
    if !want || ST.with(|s| if looping { s.borrow().no_loop == id } else { s.borrow().no_picture == id }) {
        imp::stop();
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.asked.clear();
            // pobieranie w toku nie może pokazać filmu nad inną stroną
            s.gen += 1;
        });
        set_shown(false);
        paint();
        return;
    }
    // pyta o obraz dopiero, gdy dźwięk tego utworu gra od 4 s, żeby przeskoczony utwór nic nie kosztował
    let wanted = !looping && ST.with(|s| s.borrow().wanted == id);
    let cinema = !looping && crate::cinema::on();
    let top = if ST.with(|s| s.borrow().low == key) { 360 } else { top_height() };
    // w trybie kinowym słabszy obraz gra dalej, aż przyjdzie lepszy
    let better = cinema && ST.with(|s| s.borrow().asked == key && s.borrow().height < top);
    let asked = ST.with(|s| s.borrow().asked == key) && !better;
    if !asked {
        if !better {
            imp::stop();
            ST.with(|s| s.borrow_mut().gen += 1);
            set_shown(false);
        }
        let stale = ST.with(|s| s.borrow_mut().file.take_if(|(f, _)| *f != key || better));
        if let Some((_, path)) = stale {
            discard(path);
        }
        // film już pobrany nic nie kosztuje, więc wraca też na pauzie
        let ready = ST.with(|s| s.borrow().file.is_some());
        if !wanted && !ready && (snap.paused || snap.t < 4.0) {
            paint();
            return;
        }
        let px = (w.global::<Playing>().get_video_tile_h() * w.window().scale_factor()) as f64;
        let height = if cinema { top } else { video_height(px).min(top) };
        let gen = ST.with(|s| {
            let mut s = s.borrow_mut();
            s.asked = key.clone();
            s.gen += 1;
            s.gen
        });
        if let Some((_, path)) = ST.with(|s| s.borrow().file.clone()) {
            imp::start(gen, &path.to_string_lossy(), looping.then(|| ST.with(|s| s.borrow().heat.clone())));
            paint();
            return;
        }
        ST.with(|s| s.borrow_mut().height = height);
        let path = temp_path(gen);
        let to = path.clone();
        let task = zp::rt::spawn(async move {
            if looping {
                return find_loop(cur, height, to).await;
            }
            let got = zp::stream::zvideo_file(id, height, false, to).await?;
            Ok(got.then(Vec::new))
        });
        let _ = slint::spawn_local(async move {
            let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            if ST.with(|s| s.borrow().gen != gen) || !matches!(got, Ok(Some(_))) {
                discard(path.clone());
            }
            if ST.with(|s| s.borrow().gen != gen) {
                return;
            }
            match got {
                Ok(Some(heat)) => {
                    imp::start(gen, &path.to_string_lossy(), looping.then(|| heat.clone()));
                    ST.with(|s| {
                        let mut s = s.borrow_mut();
                        (s.file, s.heat) = (Some((key, path)), heat);
                    });
                }
                Ok(None) => none(&key),
                // sieć albo dysk, a nie film bez obrazu: bez szukania zamiennika; ponownie przy następnym wejściu
                Err(e) => {
                    zp::diag::warn(format!("[app] video: {e}"));
                    let wanted = ST.with(|s| std::mem::take(&mut s.borrow_mut().wanted));
                    if wanted == key {
                        crate::toast::push(zp::i18n::current().get("loadFailed"), crate::toast::Tone::Error);
                    }
                    paint();
                }
            }
        });
        paint();
        return;
    }
    imp::place();
    paint();
}

/// Pierwsza klatka albo błąd dekodera (z jego wątku przez pętlę zdarzeń).
pub(crate) fn on_event(gen: u64, ev: Ev) {
    if ST.with(|s| s.borrow().gen != gen) {
        return;
    }
    match ev {
        Ev::Playing => {
            set_shown(true);
            imp::place();
        }
        Ev::Failed => {
            imp::stop();
            set_shown(false);
            let (key, height) = ST.with(|s| (s.borrow().asked.clone(), s.borrow().height));
            if height > 360 {
                let file = ST.with(|s| {
                    let mut s = s.borrow_mut();
                    s.asked.clear();
                    s.low = key;
                    s.file.take()
                });
                if let Some((_, path)) = file {
                    discard(path);
                }
            } else {
                none(&key);
            }
            paint();
        }
    }
}

pub(crate) enum Ev {
    Playing,
    Failed,
}

// obraz spóźniony o więcej nie trafia na ekran; dalej niż SEEK_GAP taniej przewinąć niż dekodować po kolei
const LATE: f64 = 0.1;
const SEEK_GAP: f64 = 2.0;
// obraz przed dźwiękiem o tyle znaczy, że dźwięk przewinięto wstecz
const AHEAD: f64 = 0.5;
// skok zegara dźwięku: po śnie wyliczonym do klatki zegar bywa o tyle z tyłu i trzeba by go dopytywać
const STEP: f64 = 0.01;

// bit trybu kinowego w `Live::size`: cały obraz (contain) zamiast środka o proporcjach okładki (cover)
pub(crate) const CONTAIN: u64 = 1 << 63;

thread_local! {
    // pętla okładki wypełnia kwadrat także w kinie, tylko teledysk ma tam czarne pasy
    pub(crate) static LOOPS: Cell<bool> = const { Cell::new(false) };
}

/// Rozmiar klatki w px fizycznych (prostokąt okładki) i skala okna.
pub(crate) fn frame_size() -> Option<(i32, i32, f32)> {
    let k = window()?.window().scale_factor();
    let [_, _, wd, h, _] = ST.with(|s| s.borrow().area);
    let (pw, ph) = ((wd * k).round() as i32, (h * k).round() as i32);
    (pw > 0 && ph > 0).then_some((pw, ph, k))
}

pub(crate) fn pack(w: i32, h: i32) -> u64 {
    let fit = if crate::cinema::on() && !LOOPS.get() { CONTAIN } else { 0 };
    fit | (w as u64) << 32 | h as u64
}

/// x, y, szerokość i wysokość w pikselach klatki.
pub(crate) type Part = (usize, usize, usize, usize);

pub(crate) enum Next<P> {
    Pic(f64, P),
    Nothing,
    End,
}

/// Źródło klatek; żyje na wątku „zenith-video”.
pub(crate) trait Film {
    type Pic;
    fn next(&mut self) -> Result<Next<Self::Pic>, String>;
    fn seek(&mut self, t: f64) -> Result<(), String>;
    fn secs(&mut self) -> Result<f64, String>;
    /// Widoczna część klatki.
    fn shown(&self) -> Part;
    /// Wypełnia `out` częścią `part`; false znaczy, że klatki nie da się odczytać.
    fn pixels(&self, pic: &Self::Pic, part: Part, out: &mut [u32]) -> Result<bool, String>;
}

/// Zegar pętli: stoi razem z muzyką, a po LOOP_S wraca na początek.
struct Cycle {
    from: f64,
    at: f64,
    seen: Instant,
    begun: bool,
}

impl Cycle {
    fn now(&mut self, paused: bool) -> f64 {
        let dt = self.seen.elapsed().as_secs_f64();
        self.seen = Instant::now();
        if self.begun && !paused {
            self.at = (self.at + dt) % LOOP_S;
        }
        self.from + self.at
    }
}

/// Dekoduje po kolei i oddaje klatkę do `draw`, gdy dojdzie do niej zegar dźwięku. Póki okno nie narysuje klatki
/// czekającej w jego kolejce (`queued`), kolejne przepadają zamiast się piętrzyć.
pub(crate) fn play<F: Film>(
    film: &mut F,
    heat: Option<Vec<(f64, f64)>>,
    stop: &AtomicBool,
    size: &AtomicU64,
    queued: &AtomicBool,
    mut draw: impl FnMut(&F, &F::Pic, Part) -> Result<(), String>,
) -> Result<(), String> {
    let mut cycle = None;
    if let Some(heat) = heat {
        let from = loop_start(&heat, film.secs()?);
        film.seek(from)?;
        cycle = Some(Cycle { from, at: 0.0, seen: Instant::now(), begun: false });
    }
    let mut pending: Option<(f64, F::Pic)> = None;
    let mut last = 0.0;
    // cel ostatniego przewinięcia, póki dekoder do niego nie dojdzie: klatka kluczowa bywa 5 s wcześniej,
    // a ponowne przewijanie do niej kręciłoby się w kółko
    let mut aimed: Option<f64> = None;
    // ostatnia narysowana klatka: na pauzie nowej nie będzie, a miejsce na obraz może zmienić proporcje
    let mut held: Option<(F::Pic, Part)> = None;
    while !stop.load(Ordering::Relaxed) {
        let snap = headless::shown_snapshot();
        let a = cycle.as_mut().map_or(snap.t, |c| c.now(snap.paused));
        let Some(t) = pending.as_ref().map(|p| p.0) else {
            match film.next()? {
                Next::Pic(t, pic) => {
                    last = t;
                    pending = Some((t, pic));
                    // pętla rusza od klatki kluczowej, inaczej każdy powrót dekodowałby sekundy, których nie widać
                    if let Some(c) = cycle.as_mut().filter(|c| !c.begun) {
                        *c = Cycle { from: last, at: 0.0, seen: Instant::now(), begun: true };
                    }
                }
                // koniec obrazu: dźwięk przewinięty wstecz zaczyna go od nowa, inaczej czeka
                Next::End if a < last - AHEAD => {
                    film.seek(a)?;
                    aimed = Some(a);
                    last = a;
                }
                Next::End => std::thread::sleep(Duration::from_millis(100)),
                // pusta odpowiedź nie może kręcić pętli na pełnym rdzeniu
                Next::Nothing => std::thread::sleep(Duration::from_millis(5)),
            }
            continue;
        };
        let behind = a - t > SEEK_GAP && aimed.is_none_or(|x| a - x > SEEK_GAP);
        if behind || t - a > AHEAD {
            film.seek(a)?;
            aimed = Some(a);
            last = a;
            pending = None;
            continue;
        }
        if t > a + STEP {
            if let Some((pic, part)) = held.as_mut().filter(|_| snap.paused && !queued.load(Ordering::Acquire)) {
                let now = fit(film.shown(), size.load(Ordering::Relaxed));
                if now != *part {
                    draw(film, pic, now)?;
                    *part = now;
                }
            }
            // klatka z przyszłości: w pauzie zegar stoi, więc wystarczy zaglądać rzadko
            let rate = na::playback_rate().max(0.25);
            let wait = if snap.paused { 0.1 } else { ((t - a) / rate).min(0.05) };
            std::thread::sleep(Duration::from_secs_f64(wait));
            continue;
        }
        let Some((_, pic)) = pending.take() else { continue };
        // po przewinięciu dekoder idzie od klatki kluczowej; tych sprzed zegara nie warto rysować
        if a - t > LATE {
            continue;
        }
        aimed = None;
        if queued.load(Ordering::Acquire) {
            continue;
        }
        let part = fit(film.shown(), size.load(Ordering::Relaxed));
        draw(film, &pic, part)?;
        held = Some((pic, part));
    }
    Ok(())
}

/// Część klatki dla miejsca zapisanego przez `pack`.
fn fit(shown: Part, packed: u64) -> Part {
    let target = match ((packed >> 32 & 0x7fff_ffff) as usize, (packed & 0xffff_ffff) as usize) {
        _ if packed & CONTAIN != 0 => None,
        (0, _) | (_, 0) => None,
        s => Some(s),
    };
    crop(shown, target)
}

/// Współczynniki YUV → RGB w 1/4096: skala Y, V→R, U→G, V→G, U→B i przesunięcie Y.
pub(crate) fn matrix(hd: bool, full: bool) -> [i32; 6] {
    let (kr, kb) = if hd { (0.2126, 0.0722) } else { (0.299, 0.114) };
    let kg = 1.0 - kr - kb;
    // zakres ograniczony: Y 16–235, U i V 16–240
    let (ys, cs, y0) = if full { (1.0, 1.0, 0) } else { (255.0 / 219.0, 255.0 / 224.0, 16) };
    let q = |v: f64| (v * 4096.0).round() as i32;
    [
        q(ys),
        q(2.0 * (1.0 - kr) * cs),
        q(2.0 * kb * (1.0 - kb) / kg * cs),
        q(2.0 * kr * (1.0 - kr) / kg * cs),
        q(2.0 * (1.0 - kb) * cs),
        y0,
    ]
}

#[inline(always)]
pub(crate) fn bgra(y: u8, u: u8, v: u8, m: &[i32; 6]) -> u32 {
    let (y, u, v) = ((y as i32 - m[5]) * m[0], u as i32 - 128, v as i32 - 128);
    let ch = |x: i32| ((x + 2048) >> 12).clamp(0, 255) as u32;
    let (r, g, b) = (ch(y + m[1] * v), ch(y - m[2] * u - m[3] * v), ch(y + m[4] * u));
    0xff00_0000 | r << 16 | g << 8 | b
}

type Row = unsafe fn(&mut [u32], &[u8], &[u8], usize, &[i32; 6]);

/// Zamiana wiersza NV12 na BGRA, na procesorze z AVX2 po 16 pikseli naraz.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn nv12() -> Row {
    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("avx2") {
        return row_avx2;
    }
    row
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn row_avx2(out: &mut [u32], luma: &[u8], chroma: &[u8], left: usize, m: &[i32; 6]) {
    row(out, luma, chroma, left, m);
}

/// Dwa piksele obok siebie mają wspólny kolor; `left` = 1, gdy wiersz zaczyna się od drugiego z pary.
#[inline(always)]
fn row(out: &mut [u32], luma: &[u8], chroma: &[u8], left: usize, m: &[i32; 6]) {
    let m = *m;
    let left = left.min(out.len());
    for (o, y) in out.iter_mut().zip(luma).take(left) {
        *o = bgra(*y, chroma[0], chroma[1], &m);
    }
    let (luma, chroma) = (&luma[left..], &chroma[2 * left..]);
    let (pairs, last) = out[left..].as_chunks_mut::<2>();
    let n = pairs.len();
    let (ys, uvs) = (&luma.as_chunks::<2>().0[..n], &chroma.as_chunks::<2>().0[..n]);
    // po indeksie: iterator par nie zawsze się wkleja, a wtedy pętla liczy po jednym pikselu
    for i in 0..n {
        let ([a, b], [u, v]) = (ys[i], uvs[i]);
        pairs[i] = [bgra(a, u, v, &m), bgra(b, u, v, &m)];
    }
    if let [o] = last {
        *o = bgra(luma[2 * n], chroma[2 * n], chroma[2 * n + 1], &m);
    }
}

/// Środek widocznej części o proporcjach celu; bez celu cała widoczna część.
pub(crate) fn crop(
    (sx, sy, vw, vh): Part,
    target: Option<(usize, usize)>,
) -> Part {
    let Some((w, h)) = target else { return (sx, sy, vw, vh) };
    let (cw, ch) = if vw * h > vh * w { ((vh * w / h).max(1), vh) } else { (vw, (vw * h / w).max(1)) };
    (sx + (vw - cw) / 2, sy + (vh - ch) / 2, cw, ch)
}

#[cfg(windows)]
mod imp {
    use super::{frame_size, matrix, nv12, on_event, pack, play, window, Ev, Film, Next, Part, CONTAIN, LOOPS, ST};
    use crate::layers::motion::{Ease, Step};
    use crate::layers::windows::{Compositor, Node};
    use slint::ComponentHandle;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use windows::core::{w, Interface, Result, GUID, HSTRING};
    use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
        BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
    };
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::Win32::System::LibraryLoader::LoadLibraryW;
    use windows::Win32::System::Variant::{VARIANT, VT_I4, VT_I8};
    use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};
    struct Live {
        gen: u64,
        stop: Arc<AtomicBool>,
        // proporcje celu dla wątku dekodera: CONTAIN | szerokość << 32 | wysokość
        size: Arc<AtomicU64>,
        comp: Rc<Compositor>,
        node: Option<Node>,
        // okno warstwy, na którym wątek dekodera maluje sam, bez budzenia okna programu
        to: Arc<Mutex<Option<isize>>>,
        // ostatnia klatka gorszej wersji filmu stoi pod nową, aż ta się pojawi; inaczej pełny ekran czerniał na 0,15 s
        last: Option<Node>,
        // klatka w px obrazu; do celu skaluje ją kompozytor
        frame: (i32, i32),
        // zanikanie okładki pod obrazem rusza raz, a `place` woła się przy każdej klatce
        on: bool,
        // to samo miejsce nie idzie do kompozytora 25 razy na sekundę
        placed: Option<([f32; 6], bool)>,
    }

    impl Drop for Live {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            // okno warstwy wraca do zapasu i zaraz dostanie cudze piksele
            *self.to.lock().unwrap_or_else(|p| p.into_inner()) = None;
            (self.node, self.last) = (None, None);
            let _ = self.comp.commit();
        }
    }

    thread_local! {
        static V: RefCell<Option<Live>> = const { RefCell::new(None) };
    }

    /// `heat` to pętla animowanej okładki, None teledysk w rytmie dźwięku.
    pub fn start(gen: u64, path: &str, heat: Option<Vec<(f64, f64)>>) {
        let last = V.with(|v| v.borrow_mut().take()).and_then(|mut l| l.node.take());
        let comp = window()
            .and_then(|w| crate::chrome::hwnd_of(&w))
            .map(crate::layers::windows::shared);
        let comp = match comp {
            Some(Ok(c)) => c,
            Some(Err(e)) => return zenith_player_lib::diag::warn(format!("[app] video: {e}")),
            None => return,
        };
        LOOPS.set(heat.is_some());
        let packed = frame_size().map_or(0, |(w, h, _)| pack(w, h));
        let (stop, size) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(packed)));
        let to = Arc::new(Mutex::new(None));
        let (s, z, t, path) = (stop.clone(), size.clone(), to.clone(), path.to_string());
        let spawned = std::thread::Builder::new()
            .name("zenith-video".into())
            .spawn(move || decode(gen, &path, heat, &s, &z, &t));
        if spawned.is_err() {
            return on_event(gen, Ev::Failed);
        }
        V.with(|v| *v.borrow_mut() = Some(Live { gen, stop, size, comp, node: None, to, last, frame: (0, 0), on: false, placed: None }));
    }

    /// Krok przed treścią błędu: Windows na wszystkie odpowiada tym samym „za mało pamięci”.
    fn at(step: &'static str) -> impl Fn(windows::core::Error) -> String {
        move |e| format!("{step}: {e}")
    }

    /// Bitmapa trzymana między klatkami: strony nowej system zeruje przy każdym zapisie.
    struct Canvas {
        dc: HDC,
        bmp: HBITMAP,
        old: HGDIOBJ,
        bits: *mut u32,
        size: (i32, i32),
    }

    impl Canvas {
        fn new((w, h): (i32, i32)) -> Result<Canvas> {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            // SAFETY: bmi i bits żyją przez wywołania; DC i bitmapę zwalnia Drop, a przy błędzie DC wraca od razu
            unsafe {
                let dc = CreateCompatibleDC(None);
                let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).inspect_err(|_| {
                    let _ = DeleteDC(dc);
                })?;
                Ok(Canvas { dc, bmp, old: SelectObject(dc, bmp.into()), bits: bits.cast(), size: (w, h) })
            }
        }

        fn pixels(&mut self) -> &mut [u32] {
            // SAFETY: bufor DIB ma w·h pikseli 32-bitowych i żyje razem z bitmapą
            unsafe { std::slice::from_raw_parts_mut(self.bits, (self.size.0 * self.size.1) as usize) }
        }

        /// Na okno tego samego rozmiaru; bez podania go DWM na pełnym ekranie nie pokazywał nowej klatki.
        fn show(&self, to: HWND) -> Result<()> {
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
                BlendFlags: 0,
            };
            let (at, size) = (POINT::default(), SIZE { cx: self.size.0, cy: self.size.1 });
            // SAFETY: DC z `new` żyje razem z `self`, a okno nie znika, póki `Live::to` jest zajęte
            unsafe { UpdateLayeredWindow(to, None, None, Some(&size), Some(self.dc), Some(&at), COLORREF(0), Some(&blend), ULW_ALPHA) }
        }
    }

    impl Drop for Canvas {
        fn drop(&mut self) {
            // SAFETY: uchwyty z `new`, zwalniane raz; bitmapa wychodzi z DC, zanim zniknie
            unsafe {
                SelectObject(self.dc, self.old);
                let _ = DeleteObject(self.bmp.into());
                let _ = DeleteDC(self.dc);
            }
        }
    }

    /// Klatka prosto z dekodera do bitmapy i na okno warstwy; wątek okna zakłada ją tylko i zmienia jej rozmiar.
    fn paint(
        canvas: &mut Option<Canvas>,
        to: &Mutex<Option<isize>>,
        part: Part,
        fill: impl FnOnce(&mut [u32]) -> std::result::Result<bool, String>,
        by_window: impl FnOnce(Vec<u32>, i32, i32),
    ) -> std::result::Result<(), String> {
        let size = (part.2 as i32, part.3 as i32);
        let same = canvas.as_ref().is_some_and(|c| c.size == size);
        if !same {
            // stara bitmapa znika, zanim powstanie nowa
            *canvas = None;
        }
        let c = match canvas {
            Some(c) => c,
            None => canvas.insert(Canvas::new(size).map_err(at("bitmap"))?),
        };
        if !fill(c.pixels())? {
            return Ok(());
        }
        let to = to.lock().unwrap_or_else(|p| p.into_inner());
        match to.filter(|_| same) {
            Some(hwnd) => {
                let _ = c.show(HWND(hwnd as *mut _));
            }
            None => by_window(c.pixels().to_vec(), size.0, size.1),
        }
        Ok(())
    }

    pub fn stop() {
        let old = V.with(|v| v.borrow_mut().take());
        drop(old);
    }

    /// Pierwsza klatka tworzy warstwę nad okładką, a klatka o nowym rozmiarze zmienia ją razem ze skalą.
    fn show(gen: u64, px: &[u32], w: i32, h: i32) {
        let first = V.with(|v| {
            let mut v = v.borrow_mut();
            let Some(l) = v.as_mut().filter(|l| l.gen == gen) else { return false };
            l.frame = (w, h);
            if let Some(node) = l.node.as_ref() {
                let _ = node.update(px, w, h);
                return false;
            }
            let owner = window().and_then(|win| crate::chrome::hwnd_of(&win));
            match owner.map(|o| l.comp.layer(o, None, px, w, h)) {
                Some(Ok(n)) => {
                    *l.to.lock().unwrap_or_else(|p| p.into_inner()) = n.hwnd().map(|h| h.0 as isize);
                    l.node = Some(n);
                }
                Some(Err(e)) => zenith_player_lib::diag::warn(format!("[app] video: {e}")),
                None => {}
            }
            l.node.is_some()
        });
        if first {
            slint::Timer::single_shot(std::time::Duration::from_millis(450), move || {
                V.with(|v| {
                    if let Some(l) = v.borrow_mut().as_mut().filter(|l| l.gen == gen && l.last.is_some()) {
                        l.last = None;
                        let _ = l.comp.commit();
                    }
                });
            });
            on_event(gen, Ev::Playing);
        }
        place();
    }

    /// Warstwa na prostokącie okładki, z zaokrąglonymi rogami; skala idzie przez kompozytor, bez ponownego dekodowania.
    pub fn place() {
        let (Some((pw, ph, k)), Some(w)) = (frame_size(), window()) else { return };
        let [x, y, _, _, r] = ST.with(|s| s.borrow().area);
        let left = crate::layers::flip_x(w.window(), x * k, pw as f32);
        let shown = ST.with(|s| s.borrow().shown);
        V.with(|v| {
            let mut v = v.borrow_mut();
            let Some(l) = v.as_mut() else { return };
            let packed = pack(pw, ph);
            l.size.store(packed, Ordering::Relaxed);
            let (fw, fh) = (l.frame.0 as f32, l.frame.1 as f32);
            let Some(node) = l.node.as_mut().filter(|_| fw > 0.0 && fh > 0.0) else { return };
            let (pw, ph) = (pw as f32, ph as f32);
            // cover: klatka ma już proporcje okładki; contain: cała klatka na środku czarnego tła
            let s = if packed & CONTAIN != 0 { (pw / fw).min(ph / fh) } else { pw / fw };
            let to = Some(([left + (pw - fw * s) / 2.0, y * k + (ph - fh * s) / 2.0, fw, fh, s, r * k / s], shown));
            if std::mem::replace(&mut l.placed, to) == to {
                return;
            }
            let _ = l.comp.scale_fixed(node, s);
            let _ = node.place(left + (pw - fw * s) / 2.0, y * k + (ph - fh * s) / 2.0);
            let _ = l.comp.clip_round(node, fw, fh, r * k / s);
            // obraz dopiero, gdy naprawdę gra, przez 0,4 s ease
            let fade = Step { at: 0.0, secs: 0.4, from: 0.0, to: 1.0, ease: Ease::Css(0.25, 0.1, 0.25, 1.0) };
            let _ = match shown {
                true if l.on => Ok(()),
                true => l.comp.motion(&[fade]).and_then(|a| node.fade(&a)),
                false => node.set_opacity(0.0),
            };
            l.on = shown;
            let _ = l.comp.commit();
        });
    }

    fn decode(
        gen: u64,
        path: &str,
        heat: Option<Vec<(f64, f64)>>,
        stop: &AtomicBool,
        size: &AtomicU64,
        to: &Mutex<Option<isize>>,
    ) {
        // SAFETY: COM i Media Foundation tylko na tym wątku; czytnik znika w `run`, zanim padnie MFShutdown
        unsafe {
            let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            // Windows N nie ma tej biblioteki, a wywołanie z brakującej (/DELAYLOAD) zamknęłoby program
            let media = LoadLibraryW(w!("mfplat.dll")).is_ok();
            let result = match com && media && MFStartup(MF_VERSION, MFSTARTUP_LITE).is_ok() {
                true => {
                    let r = run(gen, path, heat, stop, size, to);
                    let _ = MFShutdown();
                    r
                }
                false => Err(windows::core::Error::from_thread().to_string()),
            };
            if com {
                CoUninitialize();
            }
            if let Err(e) = result {
                if !stop.load(Ordering::Relaxed) {
                    zenith_player_lib::diag::warn(format!("[app] video: {e}"));
                    let _ = slint::invoke_from_event_loop(move || on_event(gen, Ev::Failed));
                }
            }
        }
    }

    unsafe fn seek(reader: &IMFSourceReader, t: f64) -> Result<()> {
        let mut pv = PROPVARIANT::default();
        // SAFETY: VT_I8 w unii PROPVARIANT to pole hVal; nic do zwalniania
        unsafe {
            (*pv.Anonymous.Anonymous).vt = VT_I8;
            (*pv.Anonymous.Anonymous).Anonymous.hVal = (t.max(0.0) * 1e7) as i64;
            reader.SetCurrentPosition(&GUID::zeroed(), &pv)
        }
    }

    /// Jeden wątek dekodera: wielowątkowy H.264 trzyma osobne bufory klatek na każdy wątek.
    // tryb niskiego opóźnienia oddaje klatki w kolejności dekodowania, z czasami, które rozjeżdżają się z dźwiękiem
    unsafe fn one_thread(reader: &IMFSourceReader, stream: u32) {
        let Ok(ex) = reader.cast::<IMFSourceReaderEx>() else { return };
        for i in 0..4 {
            let (mut cat, mut mft) = (GUID::zeroed(), None);
            // SAFETY: wskaźniki na lokalne zmienne żyją do końca wywołania
            if unsafe { ex.GetTransformForStream(stream, i, Some(&mut cat), &mut mft) }.is_err() {
                return;
            }
            let Some(mft) = mft.filter(|_| cat == MFT_CATEGORY_VIDEO_DECODER) else { continue };
            let Ok(api) = mft.cast::<ICodecAPI>() else { return };
            let mut v = VARIANT::default();
            // dekoder Microsoftu przyjmuje tylko VT_I4, choć dokumentacja podaje VT_UI4
            // SAFETY: VT_I4 w unii VARIANT to pole lVal
            unsafe {
                (*v.Anonymous.Anonymous).vt = VT_I4;
                (*v.Anonymous.Anonymous).Anonymous.lVal = 1;
                if let Err(e) = api.SetValue(&CODECAPI_AVDecNumWorkerThreads, &v) {
                    zenith_player_lib::diag::warn(format!("[Zenith] video decoder threads: {e}"));
                }
            }
            return;
        }
    }

    unsafe fn run(
        gen: u64,
        path: &str,
        heat: Option<Vec<(f64, f64)>>,
        stop: &AtomicBool,
        size: &AtomicU64,
        to: &Mutex<Option<isize>>,
    ) -> std::result::Result<(), String> {
        // SAFETY: czytnik żyje do końca tej funkcji, na wątku, który włączył MF
        let mut film = unsafe { Mf::open(path) }.map_err(at("open"))?;
        let queued = Arc::new(AtomicBool::new(false));
        let mut canvas = None;
        play(&mut film, heat, stop, size, &queued, |film: &Mf, pic: &IMFSample, part| {
            paint(&mut canvas, to, part, |px| film.pixels(pic, part, px), |px, w, h| {
                queued.store(true, Ordering::Release);
                let done = queued.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    show(gen, &px, w, h);
                    done.store(false, Ordering::Release);
                });
            })
        })
    }

    struct Mf {
        reader: IMFSourceReader,
        fmt: Format,
    }

    const VS: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

    impl Mf {
        unsafe fn open(path: &str) -> Result<Mf> {
            // SAFETY: wywołania na wątku, który włączył MF
            unsafe {
                // NV12 prosto z dekodera: procesor wideo MF trzymałby własną pulę klatek RGB
                let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), None)?;
                // teledysk z „formats” niesie też dźwięk, który tu nie jest potrzebny
                reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
                reader.SetStreamSelection(VS, true)?;
                let mt = MFCreateMediaType()?;
                mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
                reader.SetCurrentMediaType(VS, None, &mt)?;
                one_thread(&reader, VS);
                let fmt = format(&reader)?;
                Ok(Mf { reader, fmt })
            }
        }

        unsafe fn read(&mut self) -> Result<Next<IMFSample>> {
            let (mut flags, mut ts, mut sample) = (0u32, 0i64, None);
            // SAFETY: wskaźniki na lokalne zmienne żyją do końca wywołania
            unsafe {
                self.reader.ReadSample(VS, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample))?;
                if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                    self.fmt = format(&self.reader)?;
                }
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(Next::End);
            }
            Ok(sample.map_or(Next::Nothing, |s| Next::Pic(ts as f64 / 1e7, s)))
        }
    }

    impl Film for Mf {
        type Pic = IMFSample;
        fn next(&mut self) -> std::result::Result<Next<IMFSample>, String> {
            // SAFETY: jak w `open`
            unsafe { self.read() }.map_err(at("read"))
        }
        fn seek(&mut self, t: f64) -> std::result::Result<(), String> {
            // SAFETY: jak w `open`
            unsafe { seek(&self.reader, t) }.map_err(at("seek"))
        }
        fn secs(&mut self) -> std::result::Result<f64, String> {
            // SAFETY: jak w `open`
            let d = unsafe {
                self.reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            };
            let d = d.and_then(|d| u64::try_from(&d)).map_err(|e| e.to_string())?;
            Ok(d as f64 / 1e7)
        }
        fn shown(&self) -> Part {
            self.fmt.shown
        }
        fn pixels(&self, pic: &IMFSample, part: Part, out: &mut [u32]) -> std::result::Result<bool, String> {
            // SAFETY: próbka i czytnik są z tego wątku
            unsafe { frame(pic, &self.fmt, part, out) }.map_err(at("frame"))
        }
    }

    /// Dekoder po pierwszej próbce podaje rozmiar wyrównany do 16 px; widoczna część to apertura.
    unsafe fn format(reader: &IMFSourceReader) -> Result<Format> {
        // SAFETY: jak w `open`
        unsafe {
            let cur = reader.GetCurrentMediaType(VS)?;
            let fs = cur.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (vw, vh) = ((fs >> 32) as usize, (fs & 0xffff_ffff) as usize);
            let mut area = [0u8; size_of::<MFVideoArea>()];
            let shown = cur
                .GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None)
                .ok()
                .map(|_| std::ptr::read_unaligned(area.as_ptr().cast::<MFVideoArea>()))
                .map(|a| (a.OffsetX.value.max(0) as usize, a.OffsetY.value.max(0) as usize, a.Area.cx as usize, a.Area.cy as usize))
                .filter(|(x, y, w, h)| {
                    *w > 0 && *h > 0 && x.checked_add(*w).is_some_and(|e| e <= vw) && y.checked_add(*h).is_some_and(|e| e <= vh)
                })
                .unwrap_or((0, 0, vw, vh));
            let stride = cur.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(vw as i32, |s| s as i32);
            // bez znacznika: HD to BT.709, mniejsze BT.601; zakres zwykle ograniczony 16–235
            let hd = cur.GetUINT32(&MF_MT_YUV_MATRIX).map_or(vh >= 720, |m| m == MFVideoTransferMatrix_BT709.0 as u32);
            let full = cur.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).is_ok_and(|r| r == MFNominalRange_0_255.0 as u32);
            Ok(Format { vh, stride, shown, matrix: matrix(hd, full) })
        }
    }

    struct Format {
        vh: usize,
        stride: i32,
        matrix: [i32; 6],
        shown: Part,
    }

    /// Piksele prostokąta (x, y, szerokość, wysokość) klatki NV12 w jej rozdzielczości, jako BGRA.
    unsafe fn frame(sample: &IMFSample, f: &Format, (cx, cy, cw, ch): Part, out: &mut [u32]) -> Result<bool> {
        // SAFETY: bufor zablokowany na czas czytania; płaszczyzna Y ma vh wierszy, za nią UV o połowie wierszy
        unsafe {
            let buf = match sample.GetBufferCount()? {
                1 => sample.GetBufferByIndex(0)?,
                _ => sample.ConvertToContiguousBuffer()?,
            };
            let (mut scan0, mut pitch, mut len) = (std::ptr::null_mut::<u8>(), 0i32, None);
            let two = buf.cast::<IMF2DBuffer>().ok();
            match &two {
                Some(b) => b.Lock2D(&mut scan0, &mut pitch)?,
                None => {
                    let mut n = 0u32;
                    buf.Lock(&mut scan0, None, Some(&mut n))?;
                    pitch = f.stride.abs();
                    len = Some(n as usize);
                }
            }
            // obraz od dołu (ujemny pitch) albo bufor krótszy niż Y i UV dałyby odczyt poza pamięcią
            let fits = pitch > 0
                && cx + cw <= pitch as usize
                && cy + ch <= f.vh
                && len.is_none_or(|n| n >= pitch as usize * f.vh * 3 / 2);
            let pitch = pitch as usize;
            let row = nv12();
            let (left, pair) = (cx % 2, cx - cx % 2);
            for (i, to) in out.chunks_exact_mut(cw.max(1)).take(if fits { ch } else { 0 }).enumerate() {
                let y = cy + i;
                let luma = std::slice::from_raw_parts(scan0.add(y * pitch + cx), cw);
                let chroma = std::slice::from_raw_parts(scan0.add(pitch * (f.vh + y / 2) + pair), pitch - pair);
                row(to, luma, chroma, left, &f.matrix);
            }
            match &two {
                Some(b) => b.Unlock2D()?,
                None => buf.Unlock()?,
            }
            Ok(fits)
        }
    }

}

#[cfg(not(windows))]
use crate::video_soft as imp;

#[cfg(test)]
mod tests {
    #[test]
    fn a_loop_starts_at_the_most_replayed_moment_away_from_the_credits() {
        use super::loop_start;
        assert_eq!(loop_start(&[(2.0, 1.0), (60.0, 0.9), (90.0, 0.9), (195.0, 1.0)], 200.0), 60.0);
        assert_eq!(loop_start(&[], 200.0), 70.0);
        assert_eq!(loop_start(&[(5.0, 1.0)], 200.0), 70.0);
        // film krótszy niż pętla z marginesami
        assert_eq!(loop_start(&[], 15.0), 1.5);
    }

    #[test]
    fn video_quality_follows_the_tile() {
        assert_eq!(super::video_height(226.0), 240);
        assert_eq!(super::video_height(337.0), 360);
        assert_eq!(super::video_height(700.0), 720);
        assert_eq!(super::video_height(5000.0), 1440);
    }

    #[test]
    fn frames_are_cropped_like_object_fit_cover() {
        use super::crop;
        // 4×2 do kwadratu: środkowe 2×2; do 2×1 całość; tryb kinowy (bez celu) całość
        assert_eq!(crop((0, 0, 4, 2), Some((1, 1))), (1, 0, 2, 2));
        assert_eq!(crop((0, 0, 4, 2), Some((2, 1))), (0, 0, 4, 2));
        assert_eq!(crop((0, 0, 4, 2), None), (0, 0, 4, 2));
        // apertura przesunięta o wyrównanie dekodera, cel wyższy niż obraz
        assert_eq!(crop((2, 4, 640, 360), Some((1, 1))), (142, 4, 360, 360));
        assert_eq!(crop((0, 0, 640, 360), Some((4, 3))), (80, 0, 480, 360));
        let square = 90_u64 << 32 | 90;
        assert_eq!(super::fit((0, 0, 640, 360), square), (140, 0, 360, 360));
        assert_eq!(super::fit((0, 0, 640, 360), square | super::CONTAIN), (0, 0, 640, 360));
    }

    #[test]
    fn nv12_turns_into_the_same_colors_as_media_foundation() {
        use super::{bgra, matrix};
        let (sd, hd) = (matrix(false, false), matrix(true, false));
        assert_eq!(bgra(235, 128, 128, &hd), 0xffff_ffff);
        assert_eq!(bgra(16, 128, 128, &sd), 0xff00_0000);
        // czerwień BT.709 (63, 102, 240) i BT.601 (81, 90, 240) z dokładnością zaokrągleń
        let near = |p: u32, rgb: [u32; 3]| [p >> 16 & 0xff, p >> 8 & 0xff, p & 0xff].iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 3);
        assert!(near(bgra(63, 102, 240, &hd), [255, 0, 0]));
        assert!(near(bgra(81, 90, 240, &sd), [255, 0, 0]));
        assert_eq!(bgra(255, 128, 128, &matrix(true, true)), 0xffff_ffff);
    }

    #[test]
    fn a_row_is_the_same_whichever_way_it_is_counted() {
        use super::{bgra, matrix, nv12, row};
        let m = matrix(false, false);
        let luma: Vec<u8> = (0..99u32).map(|i| (i * 37) as u8).collect();
        let chroma: Vec<u8> = (0..102u32).map(|i| (i * 91 + 5) as u8).collect();
        for (from, len) in [(0, 98), (1, 98), (0, 97), (1, 1), (5, 40)] {
            let want: Vec<_> = (from..from + len).map(|x| bgra(luma[x], chroma[x & !1], chroma[x & !1 | 1], &m)).collect();
            for f in [row as super::Row, nv12()] {
                let mut got = vec![0; len];
                // SAFETY: `nv12` sprawdza, czy procesor zna AVX2
                unsafe { f(&mut got, &luma[from..], &chroma[from & !1..], from % 2, &m) };
                assert_eq!(got, want);
            }
        }
    }
}
