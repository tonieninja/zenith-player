// Teledysk w okładce jak CoverVideo.tsx i useMusicVideo.ts: nieme wideo idzie za zegarem silnika dźwięku.
// Animowana okładka (CoverLoop.tsx) to ten sam obraz, tylko 8 s w pętli na własnym zegarze i bez proporcji 16:9.
// Windows: plik z teledyskiem dekoduje Media Foundation na osobnym wątku, klatki trafiają do warstwy DWM nad okładką.
use crate::ui::{AppWindow, Nav, Playing};
use serde_json::Value;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::path::PathBuf;
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp};

const HEIGHTS: [u32; 6] = [240, 360, 480, 720, 1080, 1440];
// shortcut: kafelek i tryb kinowy biorą najwyżej 360p, bo 480p z programowym H.264 to ~70 MB (release, 21.12)
// przy limicie 60 MB; wyżej dopiero z dekodowaniem sprzętowym prosto do warstwy
const CINEMA_HEIGHT: u32 = 360;
const LOOP_S: f64 = 8.0;

/// loopStart: najczęściej odtwarzany moment. Początek i koniec filmu to zwykle napisy, więc odpadają.
pub fn loop_start(heat: &[(f64, f64)], d: f64) -> f64 {
    let from = (d * 0.1).min(12.0);
    let to = (d - 12.0 - LOOP_S).max(from);
    let best = heat.iter().filter(|(t, _)| (from..=to).contains(t)).rev().max_by(|a, b| a.1.total_cmp(&b.1));
    best.map_or(to.min(d * 0.35), |b| b.0)
}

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
    area: [f32; 5],
    gen: u64,
    // pobrany teledysk bieżącego utworu; powrót do widoku nie pobiera go drugi raz
    file: Option<(String, PathBuf)>,
    // najczęściej odtwarzane chwile filmu z pętli
    heat: Vec<(f64, f64)>,
    // wysokość pobieranego albo pobranego obrazu; tryb kinowy pobiera lepszy
    height: u32,
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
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

fn window() -> Option<AppWindow> {
    MAIN.with(|m| m.borrow().upgrade())
}

fn plugin_on() -> bool {
    crate::settings::plugin_on("music-video")
}

fn loop_on() -> bool {
    !plugin_on() && crate::settings::plugin_on("animated-cover")
}

/// videoHeight: najmniejsza jakość, która wypełni obraz tej wysokości; 10% braku oko nie zauważy.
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

fn track() -> Value {
    headless::current_track()
}

/// Przełącznik „Audio | Wideo” (chooseVideo / chooseAudio).
pub fn choose(video: bool) {
    let cur = track();
    let id = cur["id"].as_str().unwrap_or("").to_string();
    if id.is_empty() {
        return;
    }
    if video {
        // bez dekodera obrazu „Wideo” szukałoby teledysku i podmieniało grającą piosenkę na darmo
        if !cfg!(windows) || ST.with(|s| plugin_on() && s.borrow().shown || s.borrow().wanted == id) {
            return;
        }
        if !plugin_on() {
            crate::settings::set_plugin_on("music-video", true);
        }
        let no_pic = ST.with(|s| {
            let mut s = s.borrow_mut();
            s.wanted = id.clone();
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
        if let Some((_, song)) = back.filter(|(v, _)| *v == id) {
            swap_version(song);
        }
    }
    sync();
}

/// swapVersion: teledysk ma zwykle własny wstęp, więc miejsce przenosi się tylko przy tej samej długości.
fn swap_version(to: Value) {
    let snap = headless::shown_snapshot();
    let d = snap.d.unwrap_or(0.0);
    let same = to["durationSec"].as_f64().is_some_and(|x| (x - d).abs() <= 3.0);
    headless::swap_current(to, if same { snap.t } else { 0.0 });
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
            s.swap = Some((vid.clone(), song));
            s.wanted = vid;
        });
        swap_version(video);
    });
}

/// onNoPicture: film bez ruchomego obrazu; ręcznie wybrane wideo szuka teledysku tej piosenki.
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

/// findLoop: obraz samego utworu, a gdy to samo zdjęcie, jego teledysku; None to utwór bez pętli.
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
    let want = cfg!(windows)
        && (looping || plugin_on())
        && crate::playerview::video_id(&id)
        && on_player
        && crate::engine::visible()
        && !casting;
    if !want || ST.with(|s| if looping { s.borrow().no_loop == id } else { s.borrow().no_picture == id }) {
        imp::stop();
        ST.with(|s| s.borrow_mut().asked.clear());
        set_shown(false);
        paint();
        return;
    }
    // pyta o obraz dopiero, gdy dźwięk tego utworu gra od 4 s, żeby przeskoczony utwór nic nie kosztował
    let wanted = !looping && ST.with(|s| s.borrow().wanted == id);
    let cinema = !looping && crate::cinema::on();
    // w trybie kinowym słabszy obraz gra dalej, aż przyjdzie lepszy
    let better = cinema && ST.with(|s| s.borrow().asked == key && s.borrow().height < CINEMA_HEIGHT);
    let asked = ST.with(|s| s.borrow().asked == key) && !better;
    if !asked {
        if !better {
            imp::stop();
            set_shown(false);
        }
        let stale = ST.with(|s| s.borrow_mut().file.take_if(|(f, _)| *f != key || better));
        if let Some((_, path)) = stale {
            discard(path);
        }
        if !wanted && (snap.paused || snap.t < 4.0) {
            paint();
            return;
        }
        let px = (w.global::<Playing>().get_video_tile_h() * w.window().scale_factor()) as f64;
        let height = if cinema { CINEMA_HEIGHT } else { video_height(px).min(CINEMA_HEIGHT) };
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
                    zp::diag::warn(format!("[native] wideo: {e}"));
                    ST.with(|s| s.borrow_mut().wanted.clear());
                    paint();
                }
            }
        });
        paint();
        return;
    }
    paint();
}

/// Pierwsza klatka albo błąd dekodera (z jego wątku przez pętlę zdarzeń).
fn on_event(gen: u64, ev: imp::Ev) {
    if ST.with(|s| s.borrow().gen != gen) {
        return;
    }
    match ev {
        imp::Ev::Playing => {
            set_shown(true);
            imp::place();
        }
        imp::Ev::Failed => {
            imp::stop();
            set_shown(false);
            let key = ST.with(|s| s.borrow().asked.clone());
            none(&key);
            paint();
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::{loop_start, on_event, window, LOOP_S, ST};
    use crate::layers::motion::{Ease, Step};
    use crate::layers::windows::{Compositor, Node};
    use slint::ComponentHandle;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use windows::core::{Interface, Result, GUID, HSTRING};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::Win32::System::Variant::{VARIANT, VT_I8, VT_UI4};
    use zenith_player_lib::native_audio::{self as na, headless};

    // obraz spóźniony o więcej nie trafia na ekran; dalej niż SEEK_GAP taniej przewinąć niż dekodować po kolei
    const LATE: f64 = 0.1;
    const SEEK_GAP: f64 = 2.0;
    // obraz przed dźwiękiem o tyle znaczy, że dźwięk przewinięto wstecz
    const AHEAD: f64 = 0.5;

    pub enum Ev {
        Playing,
        Failed,
    }

    // bit trybu kinowego w `Live::size`: cały obraz (contain) zamiast środka o proporcjach okładki (cover)
    const CONTAIN: u64 = 1 << 63;

    struct Live {
        gen: u64,
        stop: Arc<AtomicBool>,
        // proporcje celu dla wątku dekodera: CONTAIN | szerokość << 32 | wysokość
        size: Arc<AtomicU64>,
        comp: Rc<Compositor>,
        node: Option<Node>,
        // klatka w px obrazu; do celu skaluje ją kompozytor
        frame: (i32, i32),
        // zanikanie okładki pod obrazem rusza raz, a `place` woła się przy każdej klatce
        on: bool,
    }

    impl Drop for Live {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            self.node = None;
            let _ = self.comp.commit();
        }
    }

    thread_local! {
        static V: RefCell<Option<Live>> = const { RefCell::new(None) };
    }

    /// Rozmiar klatki w px fizycznych (prostokąt okładki) i skala okna.
    fn frame_size() -> Option<(i32, i32, f32)> {
        let k = window()?.window().scale_factor();
        let [_, _, wd, h, _] = ST.with(|s| s.borrow().area);
        let (pw, ph) = ((wd * k).round() as i32, (h * k).round() as i32);
        (pw > 0 && ph > 0).then_some((pw, ph, k))
    }

    /// `heat` to pętla animowanej okładki, None teledysk w rytmie dźwięku.
    pub fn start(gen: u64, path: &str, heat: Option<Vec<(f64, f64)>>) {
        stop();
        let comp = window()
            .and_then(|w| crate::chrome::hwnd_of(&w))
            .map(crate::layers::windows::shared);
        let comp = match comp {
            Some(Ok(c)) => c,
            Some(Err(e)) => return zenith_player_lib::diag::warn(format!("[native] wideo: {e}")),
            None => return,
        };
        let packed = frame_size().map_or(0, |(w, h, _)| pack(w, h));
        let (stop, size) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(packed)));
        let (s, z, path) = (stop.clone(), size.clone(), path.to_string());
        let spawned = std::thread::Builder::new()
            .name("zenith-video".into())
            .spawn(move || decode(gen, &path, heat, &s, &z));
        if spawned.is_err() {
            return on_event(gen, Ev::Failed);
        }
        V.with(|v| *v.borrow_mut() = Some(Live { gen, stop, size, comp, node: None, frame: (0, 0), on: false }));
    }

    fn pack(w: i32, h: i32) -> u64 {
        let fit = if crate::cinema::on() { CONTAIN } else { 0 };
        fit | (w as u64) << 32 | h as u64
    }

    pub fn stop() {
        let old = V.with(|v| v.borrow_mut().take());
        drop(old);
    }

    /// Klatka z wątku dekodera; pierwsza tworzy warstwę nad okładką.
    fn show(gen: u64, px: Vec<u32>, w: i32, h: i32) {
        let first = V.with(|v| {
            let mut v = v.borrow_mut();
            let Some(l) = v.as_mut().filter(|l| l.gen == gen) else { return false };
            l.frame = (w, h);
            if let Some(node) = l.node.as_ref() {
                let _ = node.update(&px, w, h);
                return false;
            }
            let owner = window().and_then(|win| crate::chrome::hwnd_of(&win));
            match owner.map(|o| l.comp.layer(o, None, &px, w, h)) {
                Some(Ok(n)) => l.node = Some(n),
                Some(Err(e)) => zenith_player_lib::diag::warn(format!("[native] wideo: {e}")),
                None => {}
            }
            l.node.is_some()
        });
        if first {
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
            let _ = l.comp.scale_fixed(node, s);
            let _ = node.place(left + (pw - fw * s) / 2.0, y * k + (ph - fh * s) / 2.0);
            let _ = l.comp.clip_round(node, fw, fh, r * k / s);
            // .player-view-cover-video.is-shown: obraz dopiero, gdy naprawdę gra, przez 0,4 s ease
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

    fn decode(gen: u64, path: &str, heat: Option<Vec<(f64, f64)>>, stop: &AtomicBool, size: &AtomicU64) {
        // SAFETY: COM i Media Foundation tylko na tym wątku; czytnik znika w `run`, zanim padnie MFShutdown
        unsafe {
            let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let result = match com && MFStartup(MF_VERSION, MFSTARTUP_LITE).is_ok() {
                true => {
                    let r = run(gen, path, heat, stop, size);
                    let _ = MFShutdown();
                    r
                }
                false => Err(windows::core::Error::from_thread()),
            };
            if com {
                CoUninitialize();
            }
            if let Err(e) = result {
                if !stop.load(Ordering::Relaxed) {
                    zenith_player_lib::diag::warn(format!("[native] wideo: {e}"));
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
            // SAFETY: VT_UI4 w unii VARIANT to pole ulVal
            unsafe {
                (*v.Anonymous.Anonymous).vt = VT_UI4;
                (*v.Anonymous.Anonymous).Anonymous.ulVal = 1;
                let _ = api.SetValue(&CODECAPI_AVDecNumWorkerThreads, &v);
            }
            return;
        }
    }

    /// Dekoduje po kolei i oddaje klatkę, gdy dojdzie do niej zegar dźwięku.
    unsafe fn run(
        gen: u64,
        path: &str,
        heat: Option<Vec<(f64, f64)>>,
        stop: &AtomicBool,
        size: &AtomicU64,
    ) -> Result<()> {
        // SAFETY: obiekty Media Foundation żyją do końca tej funkcji, wywołania na wątku, który włączył MF
        unsafe {
            // NV12 prosto z dekodera: procesor wideo MF trzymałby własną pulę klatek RGB
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), None)?;
            let vs = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            // teledysk z „formats” niesie też dźwięk, który tu nie jest potrzebny
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(vs, true)?;
            let mt = MFCreateMediaType()?;
            mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            reader.SetCurrentMediaType(vs, None, &mt)?;
            one_thread(&reader, vs);
            // dekoder po pierwszej próbce podaje rozmiar wyrównany do 16 px; widoczna część to apertura
            let format = || -> Result<Format> {
                let cur = reader.GetCurrentMediaType(vs)?;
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
            };
            let mut fmt = format()?;
            let mut cycle = None;
            if let Some(heat) = heat {
                let d = reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)?;
                let from = loop_start(&heat, u64::try_from(&d)? as f64 / 1e7);
                seek(&reader, from)?;
                cycle = Some(Cycle { from, at: 0.0, seen: Instant::now(), begun: false });
            }
            let mut pending: Option<(f64, IMFSample)> = None;
            let mut last = 0.0;
            // cel ostatniego przewinięcia, póki dekoder do niego nie dojdzie: klatka kluczowa bywa 5 s wcześniej,
            // a ponowne przewijanie do niej kręciłoby się w kółko
            let mut aimed: Option<f64> = None;
            // klatka czekająca w kolejce okna: póki jej nie narysuje, kolejne przepadają zamiast się piętrzyć
            let queued = Arc::new(AtomicBool::new(false));
            while !stop.load(Ordering::Relaxed) {
                let snap = headless::shown_snapshot();
                let a = cycle.as_mut().map_or(snap.t, |c| c.now(snap.paused));
                if pending.is_none() {
                    let (mut flags, mut ts, mut sample) = (0u32, 0i64, None);
                    reader.ReadSample(vs, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample))?;
                    if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                        fmt = format()?;
                    }
                    if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                        // koniec obrazu: dźwięk przewinięty wstecz zaczyna go od nowa, inaczej czeka
                        if a < last - AHEAD {
                            seek(&reader, a)?;
                            aimed = Some(a);
                            last = a;
                        } else {
                            std::thread::sleep(Duration::from_millis(100));
                        }
                        continue;
                    }
                    match sample {
                        Some(s) => {
                            last = ts as f64 / 1e7;
                            pending = Some((last, s));
                            // pętla rusza od klatki kluczowej, inaczej każdy powrót dekodowałby sekundy, których nie widać
                            if let Some(c) = cycle.as_mut().filter(|c| !c.begun) {
                                *c = Cycle { from: last, at: 0.0, seen: Instant::now(), begun: true };
                            }
                        }
                        // pusta odpowiedź bez flag nie może kręcić pętli na pełnym rdzeniu
                        None => std::thread::sleep(Duration::from_millis(5)),
                    }
                    continue;
                }
                let t = pending.as_ref().map_or(0.0, |p| p.0);
                let behind = a - t > SEEK_GAP && aimed.is_none_or(|x| a - x > SEEK_GAP);
                if behind || t - a > AHEAD {
                    seek(&reader, a)?;
                    aimed = Some(a);
                    last = a;
                    pending = None;
                    continue;
                }
                if t > a {
                    // klatka z przyszłości: w pauzie zegar stoi, więc wystarczy zaglądać rzadko
                    let rate = na::playback_rate().max(0.25);
                    let wait = if snap.paused { 0.1 } else { ((t - a) / rate).min(0.03) };
                    std::thread::sleep(Duration::from_secs_f64(wait));
                    continue;
                }
                let Some((_, sample)) = pending.take() else { continue };
                // po przewinięciu dekoder idzie od klatki kluczowej; tych sprzed zegara nie warto rysować
                if a - t > LATE {
                    continue;
                }
                aimed = None;
                if queued.load(Ordering::Acquire) {
                    continue;
                }
                let packed = size.load(Ordering::Relaxed);
                let target = match ((packed >> 32 & 0x7fff_ffff) as usize, (packed & 0xffff_ffff) as usize) {
                    _ if packed & CONTAIN != 0 => None,
                    (0, _) | (_, 0) => None,
                    s => Some(s),
                };
                let part = crop(fmt.shown, target);
                let px = frame(&sample, &fmt, part)?;
                if px.is_empty() {
                    continue;
                }
                queued.store(true, Ordering::Release);
                let done = queued.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    show(gen, px, part.2 as i32, part.3 as i32);
                    done.store(false, Ordering::Release);
                });
            }
            Ok(())
        }
    }

    struct Format {
        vh: usize,
        stride: i32,
        matrix: [i32; 6],
        // widoczny prostokąt klatki: x, y, szerokość, wysokość
        shown: (usize, usize, usize, usize),
    }

    /// Piksele prostokąta (x, y, szerokość, wysokość) klatki NV12 w jej rozdzielczości, jako BGRA.
    unsafe fn frame(sample: &IMFSample, f: &Format, (cx, cy, cw, ch): (usize, usize, usize, usize)) -> Result<Vec<u32>> {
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
            let mut out = Vec::with_capacity(if fits { cw * ch } else { 0 });
            let rows = if fits { cy..cy + ch } else { 0..0 };
            let uv = scan0.add(if fits { pitch * f.vh } else { 0 });
            for y in rows {
                let (luma, chroma) = (scan0.add(y * pitch), uv.add(y / 2 * pitch));
                for x in cx..cx + cw {
                    let c = chroma.add(x & !1);
                    out.push(bgra(*luma.add(x), *c, *c.add(1), &f.matrix));
                }
            }
            match &two {
                Some(b) => b.Unlock2D()?,
                None => buf.Unlock()?,
            }
            Ok(out)
        }
    }

    /// Współczynniki YUV → RGB w 1/4096: skala Y, V→R, U→G, V→G, U→B i przesunięcie Y.
    pub(super) fn matrix(hd: bool, full: bool) -> [i32; 6] {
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

    pub(super) fn bgra(y: u8, u: u8, v: u8, m: &[i32; 6]) -> u32 {
        let (y, u, v) = ((y as i32 - m[5]) * m[0], u as i32 - 128, v as i32 - 128);
        let ch = |x: i32| ((x + 2048) >> 12).clamp(0, 255) as u32;
        let (r, g, b) = (ch(y + m[1] * v), ch(y - m[2] * u - m[3] * v), ch(y + m[4] * u));
        0xff00_0000 | r << 16 | g << 8 | b
    }

    /// Środek widocznej części o proporcjach celu (object-fit: cover); bez celu cała widoczna część.
    pub(super) fn crop(
        (sx, sy, vw, vh): (usize, usize, usize, usize),
        target: Option<(usize, usize)>,
    ) -> (usize, usize, usize, usize) {
        let Some((w, h)) = target else { return (sx, sy, vw, vh) };
        let (cw, ch) = if vw * h > vh * w { ((vh * w / h).max(1), vh) } else { (vw, (vw * h / w).max(1)) };
        (sx + (vw - cw) / 2, sy + (vh - ch) / 2, cw, ch)
    }
}

// shortcut: obraz teledysku tylko na Windows; Linux (GStreamer + VA-API) i macOS (AVPlayerLayer) w etapie 5
#[cfg(not(windows))]
mod imp {
    // on_event obsługuje oba zdarzenia, choć bez dekodera przychodzi tylko błąd
    #[allow(dead_code)]
    pub enum Ev {
        Playing,
        Failed,
    }
    pub fn start(gen: u64, _path: &str, _heat: Option<Vec<(f64, f64)>>) {
        super::on_event(gen, Ev::Failed);
    }
    pub fn stop() {}
    pub fn place() {}
}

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

    #[cfg(windows)]
    #[test]
    fn frames_are_cropped_like_object_fit_cover() {
        use super::imp::crop;
        // 4×2 do kwadratu: środkowe 2×2; do 2×1 całość; tryb kinowy (bez celu) całość
        assert_eq!(crop((0, 0, 4, 2), Some((1, 1))), (1, 0, 2, 2));
        assert_eq!(crop((0, 0, 4, 2), Some((2, 1))), (0, 0, 4, 2));
        assert_eq!(crop((0, 0, 4, 2), None), (0, 0, 4, 2));
        // apertura przesunięta o wyrównanie dekodera, cel wyższy niż obraz
        assert_eq!(crop((2, 4, 640, 360), Some((1, 1))), (142, 4, 360, 360));
        assert_eq!(crop((0, 0, 640, 360), Some((4, 3))), (80, 0, 480, 360));
    }

    #[cfg(windows)]
    #[test]
    fn nv12_turns_into_the_same_colors_as_media_foundation() {
        use super::imp::{bgra, matrix};
        let (sd, hd) = (matrix(false, false), matrix(true, false));
        assert_eq!(bgra(235, 128, 128, &hd), 0xffff_ffff);
        assert_eq!(bgra(16, 128, 128, &sd), 0xff00_0000);
        // czerwień BT.709 (63, 102, 240) i BT.601 (81, 90, 240) z dokładnością zaokrągleń
        let near = |p: u32, rgb: [u32; 3]| [p >> 16 & 0xff, p >> 8 & 0xff, p & 0xff].iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 3);
        assert!(near(bgra(63, 102, 240, &hd), [255, 0, 0]));
        assert!(near(bgra(81, 90, 240, &sd), [255, 0, 0]));
        assert_eq!(bgra(255, 128, 128, &matrix(true, true)), 0xffff_ffff);
    }
}
