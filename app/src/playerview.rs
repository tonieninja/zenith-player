// Widok „Co gra”: okładka i poświata liczone w Ruście, opis, lista Następne z kolejki silnika.
use crate::covers::{self, Size};
use crate::ui::{AppWindow, Nav, Playing, RelRow, UpRow};
use image::RgbImage;
use serde_json::Value;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedPixelBuffer, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use zenith_player_lib as zp;
use zenith_player_lib::{cover_cache, native_audio::headless};

/// Lista pokazuje najwyżej 50 następnych utworów.
const UP_NEXT: usize = 50;
/// Section.items.slice(0, 8).
const REL_PER_SECTION: usize = 8;
const REL_LOADING: i32 = 0;
const REL_FAILED: i32 = 1;
const REL_READY: i32 = 2;
/// Poświata okładki o promieniu 28 px; obraz jest w ćwierci rozdzielczości, Slint go powiększa.
const GLOW_BLUR: f32 = 28.0;
const GLOW_RES: f32 = 0.25;
/// Układ widoku; pierwszy z listy jest domyślny.
pub const LAYOUT: &str = "zenith_player_layout";
pub const CINEMA: &str = "cinema";
pub const LAYOUTS: [(&str, &str); 6] = [
    ("classic", "playerLayoutClassic"),
    ("tabs", "playerLayoutTabs"),
    ("poster", "playerLayoutPoster"),
    ("text", "playerLayoutText"),
    ("shelf", "playerLayoutShelf"),
    (CINEMA, "playerLayoutCinema"),
];
/// Bok okładki w widoku; plakat na całą wysokość dostaje osobno pobrany większy obraz.
const ART_PX: u32 = 544;
const POSTER_PX: u32 = 1080;

/// Okładka w pliku: rozpakowana ma do 3,5 MB, a potrzebna jest tylko do liczenia obrazków.
struct Cover {
    file: Vec<u8>,
    size: (u32, u32),
}

impl Cover {
    fn new(file: Vec<u8>) -> Option<Self> {
        let size = image::ImageReader::new(std::io::Cursor::new(&file)).with_guessed_format().ok()?.into_dimensions().ok()?;
        Some(Self { file, size })
    }

    fn none() -> Self {
        Self { file: Vec::new(), size: (240, 240) }
    }

    fn open(&self) -> RgbImage {
        let img = image::load_from_memory(&self.file).map(|i| i.into_rgb8());
        img.unwrap_or_else(|_| covers::placeholder(self.size.0))
    }
}

#[derive(Default)]
struct St {
    id: String,
    rev: u64,
    index: usize,
    // okładka, szerokość opisu, rozmiar tytułu i miejsce na grzbiecie (długość, grubość) w px logicznych
    art: [f32; 2],
    meta: f32,
    title_fs: f32,
    spine: [f32; 2],
    src: Option<Arc<Cover>>,
    // utwór (gen), dla którego poszło już zapytanie o większą okładkę
    sharp: u64,
    src_url: String,
    // adres okładki, z której powstało tło sceny
    stage: Option<String>,
    // adres okładki, która stoi w widoku
    shown: String,
    // okno w zasobniku: okładki wracają dopiero przy powrocie
    rested: bool,
    // skala ekranu, dla której narysowano okładkę, grzbiet i tekst
    scale: f32,
    up_urls: Vec<String>,
    thumbs: HashMap<String, Image>,
    gen: u64,
    // Powiązane: dla którego utworu, sekcje (tytuł, wszystkie pozycje) i wiersz → (sekcja, pozycja)
    rel_id: String,
    rel_gen: u64,
    rel: Vec<(String, Vec<Value>)>,
    rel_at: Vec<(usize, usize)>,
    rel_urls: Vec<String>,
}

impl St {
    fn prune_thumbs(&mut self) {
        let (up, rel) = (&self.up_urls, &self.rel_urls);
        self.thumbs
            .retain(|url, _| up.contains(url) || rel.contains(url));
    }
}

thread_local! {
    static ST: Box<RefCell<St>> = Box::default();
    // strona odtwarzacza zamyka się po klatce bez okładki
    #[cfg(windows)]
    static LEAVING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::new(slint::Weak::default());
    static UP: Rc<VecModel<UpRow>> = Rc::new(VecModel::default());
    static REL: Rc<VecModel<RelRow>> = Rc::new(VecModel::default());
    // o te utwory kolejka już zapytała, także gdy YouTube nie znał długości
    static ASKED: RefCell<HashSet<String>> = RefCell::default();
    static ASK: slint::Timer = slint::Timer::default();
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn scale(w: &AppWindow) -> f32 {
    w.window().scale_factor()
}

/// M:ss, a od godziny h:mm:ss.
fn time(sec: f64) -> String {
    if !sec.is_finite() || sec <= 0.0 {
        return String::new();
    }
    let s = sec.floor() as u64;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

/// 11 znaków id YouTube, bez plików z dysku („L”) i utworów z własnego serwera („S”).
pub(crate) fn video_id(id: &str) -> bool {
    track_id(id) && !id.ends_with(['L', 'S', 'R'])
}

/// Czy utwór da się zapisać na dysku: z YouTube, z własnego serwera albo z archive.org.
pub(crate) fn can_download(id: &str) -> bool {
    video_id(id) || zp::media_server::is_server_id(id)
}

/// „FLAC 24/96” dla dźwięku bezstratnego: głębia w bitach i częstotliwość w kHz; pusty dla stratnego.
pub fn format_badge(format: Option<(&str, u32, u32)>, lang: &str) -> String {
    let Some((codec, rate, bits)) = format.filter(|f| f.2 > 0) else {
        return String::new();
    };
    // nazwa z pliku („WavPack”) ma już właściwe litery, a silnik podaje skrót kodeka
    let name = match codec {
        c if c.starts_with("pcm") => "WAV".into(),
        c if c.contains(|x: char| x.is_ascii_uppercase()) => c.to_string(),
        c => c.to_uppercase(),
    };
    // język, który tysiące dzieli przecinkiem, ułamek pisze z kropką
    let point = if crate::icu::grouped(10_000, lang).contains(',') { "." } else { "," };
    let khz = (f64::from(rate) / 1000.0).to_string().replace('.', point);
    format!("{name} {bits}/{khz}")
}

/// 11 znaków, więc też plik z dysku (10 znaków i „L”).
pub(crate) fn track_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub(crate) fn local_id(id: &str) -> bool {
    track_id(id) && id.ends_with('L')
}

/// Tytuł w najwyżej dwóch wierszach (-webkit-line-clamp: 2): wielokropek staje po ostatnim mieszczącym się słowie.
pub fn clamp_lines(mut lines: Vec<String>, max: usize) -> Vec<String> {
    if lines.len() > max {
        lines.truncate(max);
        lines[max - 1].push('…');
    }
    lines
}

/// Pozycja „Dalej” (kolejka za grającym) dla menu utworu.
pub fn up_at(i: usize) -> Option<Value> {
    let index = ST.with(|s| s.borrow().index);
    headless::with_queue(|q, _| q.get(index + 1 + i).cloned())
}

/// Pozycja „Podobne” dla menu utworu.
pub fn related_at(i: usize) -> Option<Value> {
    ST.with(|s| {
        let s = s.borrow();
        let &(si, j) = s.rel_at.get(i)?;
        s.rel.get(si)?.1.get(j).cloned()
    })
}

pub fn layout() -> &'static str {
    let saved = zp::prefs::value(LAYOUT);
    LAYOUTS.iter().find(|l| Some(l.0) == saved.as_deref()).unwrap_or(&LAYOUTS[0]).0
}

pub fn apply_layout(w: &AppWindow) {
    w.global::<Playing>().set_plan(layout().into());
    crate::cinema::restage(w);
}

/// Tło sceny z okładki; w układzie „Kino” liczone też przed otwarciem widoku, żeby nie zaczynał od czerni.
pub fn backdrop(w: &AppWindow) {
    if !crate::cinema::stage() && layout() != CINEMA {
        if ST.with(|s| s.borrow_mut().stage.take()).is_some() {
            let p = w.global::<Playing>();
            p.set_has_stage(false);
            p.set_stage(Image::default());
        }
        return;
    }
    scene(|_| {});
}

/// Okładka, z której trzeba policzyć nowe tło sceny; None, gdy obecne jest aktualne.
fn stale_scene() -> Option<Arc<Cover>> {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let src = s.src.clone().filter(|_| s.stage.as_ref() != Some(&s.src_url))?;
        s.stage = Some(s.src_url.clone());
        Some(src)
    })
}

/// Liczy tło sceny poza wątkiem okna, wstawia je i woła `then`; bez okładki albo z gotowym tłem od razu.
pub fn scene(then: impl FnOnce(&AppWindow) + Send + 'static) {
    let Some(src) = stale_scene() else { return with_window(then) };
    let url = ST.with(|s| s.borrow().src_url.clone());
    zp::rt::spawn_blocking(move || {
        let img = covers::stage(&src.open());
        let _ = slint::invoke_from_event_loop(move || {
            with_window(|w| {
                if let Some(img) = img.filter(|_| ST.with(|s| s.borrow().stage.as_ref() == Some(&url))) {
                    let p = w.global::<Playing>();
                    if crate::cinema::stage() && p.get_has_stage() {
                        crate::veil::all(w);
                    }
                    p.set_stage(Image::from_rgb8(img));
                    p.set_has_stage(true);
                }
                then(w);
            });
        });
    });
}

/// Okładka większa niż zwykłe 544 px: „Plakat” i scena.
fn big_art() -> bool {
    layout() == "poster" || crate::cinema::stage()
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|x| *x.borrow_mut() = w.as_weak());
    apply_layout(w);
    let p = w.global::<Playing>();
    p.set_upnext(ModelRc::from(UP.with(Rc::clone)));
    p.set_related(ModelRc::from(REL.with(Rc::clone)));
    p.on_related_open(|| with_window(related));
    p.on_turn(|x, y, width, height| {
        with_window(|w| crate::veil::start(w, [x, y, width, height], crate::veil::Kind::Fade));
    });
    p.on_play_related(|i| {
        let picked = ST.with(|s| {
            let s = s.borrow();
            let &(si, j) = s.rel_at.get(i.max(0) as usize)?;
            let (title, items) = s.rel.get(si)?;
            Some((items.get(j)?.clone(), items.clone(), title.clone()))
        });
        if let Some((t, items, title)) = picked {
            crate::play::row(&t, &items, &title, false);
        }
    });
    p.on_layout(|art, art_h, meta, fs| {
        let changed = ST.with(|s| {
            let mut s = s.borrow_mut();
            let art_changed = (s.art[0] - art).abs() > 0.5 || (s.art[1] - art_h).abs() > 0.5;
            let text_changed = (s.meta - meta).abs() > 0.5 || (s.title_fs - fs).abs() > 0.01;
            (s.art, s.meta, s.title_fs) = ([art, art_h], meta, fs);
            (art_changed, text_changed)
        });
        with_window(|w| {
            if changed.1 {
                title_lines(w);
            }
        });
        if changed.0 {
            crate::stretch::settle(("player", 0), || {
                with_window(|w| {
                    render_art(w);
                    sharpen(w);
                });
            });
        }
    });
    p.on_spine_room(|len, thick| {
        ST.with(|s| s.borrow_mut().spine = [len, thick]);
        with_window(spine);
    });
    p.on_play_up(|i| {
        let to = ST.with(|s| s.borrow().index) + 1 + i.max(0) as usize;
        if crate::play::first_click(&format!("up{to}")) {
            return;
        }
        headless::jump(to);
        crate::player::poke();
    });
    p.on_add_to(|x, y, width, height| {
        let track = headless::current_track();
        with_window(|w| crate::library::add_menu(w, [x, y, width, height], vec![track], |_| {}));
    });
    p.on_action(|a| match a.as_str() {
        "save" => crate::favorites::toggle(),
        "video" | "audio" => crate::video::choose(a == "video"),
        "cinema" => with_window(crate::cinema::toggle),
        "close" => with_window(toggle),
        _ => {}
    });
}

/// Wołane z każdego odświeżenia paska: nowy utwór albo zmiana kolejki przebudowują widok.
pub fn on_tick(w: &AppWindow, track: &Value) {
    let k = scale(w);
    let was = ST.with(|s| std::mem::replace(&mut s.borrow_mut().scale, k));
    // na ekranie o innym skalowaniu px logiczne zostają te same, więc układ sam niczego nie zgłasza
    if was != k && was > 0.0 {
        render_art(w);
        spine(w);
        crate::lyricsview::restyle(w);
        crate::video::place();
    }
    let id = track["id"].as_str().unwrap_or("").to_string();
    let rev = headless::queue_rev();
    let (track_changed, queue_changed) = ST.with(|s| {
        let s = s.borrow();
        (s.id != id, s.rev != rev)
    });
    if track_changed {
        crate::comments::on_track(w, &id);
        crate::favorites::on_track(w, track);
        on_track(w, track, id);
        related(w);
    }
    if track_changed || queue_changed {
        ST.with(|s| s.borrow_mut().rev = rev);
        up_next(w);
        crate::vocals::queue_changed();
    }
}

/// Ile osób na YouTube polubiło utwór i ile dało łapkę w dół; po włączeniu wtyczki także dla grającego.
pub fn votes(w: &AppWindow) {
    let p = w.global::<Playing>();
    let on = crate::settings::plugin_on("dislike-count");
    p.set_votes_on(on);
    p.set_votes("".into());
    if !on {
        return;
    }
    let (id, gen) = ST.with(|s| (s.borrow().id.clone(), s.borrow().gen));
    let task = zp::rt::spawn(async move { zp::votes::votes(&id).await });
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        let (Ok(Some((likes, dislikes))), Some(w)) = (task.await, weak.upgrade()) else { return };
        if ST.with(|s| s.borrow().gen) != gen {
            return;
        }
        let lang = zp::innertube::native_lang();
        let n = |v: f64| crate::icu::grouped(v as u64, &lang);
        let text = zp::i18n::current().get("voteCounts").replace("{likes}", &n(likes)).replace("{dislikes}", &n(dislikes));
        w.global::<Playing>().set_votes(text.into());
    });
}

fn on_track(w: &AppWindow, track: &Value, id: String) {
    let p = w.global::<Playing>();
    p.set_explicit(track["explicit"].as_bool().unwrap_or(false));
    // przełącznik „Audio | Wideo”; obraz umie na razie tylko Windows
    p.set_video_id(video_id(&id));
    let url = covers::url(track, Size::Big);
    let gen = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.id = id;
        s.gen += 1;
        s.gen
    });
    retitle(w);
    votes(w);
    load_art(w, track, url, gen);
}

/// Okno zostaje w zasobniku: duża okładka i jej źródło to ok. 1,5 MB. Zostaje rozmyta miniatura, żeby powrót nie mignął.
pub fn rest(w: &AppWindow) {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.rested = true;
        s.src = None;
        s.src_url.clear();
    });
    let p = w.global::<Playing>();
    p.set_art(p.get_soft());
}

/// Powrót z zasobnika albo z paska zadań: tekst i okładka grającego utworu wczytują się od nowa.
pub fn wake(w: &AppWindow) {
    crate::lyricsview::back(w);
    if ST.with(|s| std::mem::take(&mut s.borrow_mut().rested) && !s.borrow().id.is_empty()) {
        reload_art(w);
    }
}

fn reload_art(w: &AppWindow) {
    let track = headless::current_track();
    load_art(w, &track, covers::url(&track, Size::Big), ST.with(|s| s.borrow().gen));
}

fn load_art(w: &AppWindow, track: &Value, url: String, gen: u64) {
    if ST.with(|s| s.borrow().rested) {
        return;
    }
    if ST.with(|s| s.borrow().src_url == url && s.borrow().src.is_some()) {
        // ta sama okładka, ale jej liczenie z chwili otwarcia widoku wypadło ze starym `gen` i kadr zostałby pusty
        return render_art(w);
    }
    if url.is_empty() {
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.src = Some(Arc::new(Cover::none()));
            s.src_url = url;
        });
        render_art(w);
        return;
    }
    let others = [Size::Medium, Size::Small].map(|s| covers::url(track, s));
    // bok 544 px wystarcza, a większą okładkę Slint i tak powiększa dwuliniowo
    zp::rt::spawn(async move {
        let (mut bytes, lost) = covers::get(covers::cache_px(ART_PX), url.clone()).await;
        // bez sieci zostaje mniejsza okładka z paska albo z listy
        let small = std::iter::once(&url).chain(&others).flat_map(|u| [480, 240, 120].map(|px| (px, u)));
        for (px, u) in small {
            if bytes.is_none() {
                bytes = cover_cache::cached(px, u).await;
            }
        }
        let img = bytes.and_then(Cover::new);
        let full = img.is_some();
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|s| s.borrow().gen != gen || s.borrow().rested) {
                return;
            }
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.src = Some(Arc::new(img.unwrap_or_else(Cover::none)));
                // szara nuta zapisana pod tym adresem zostałaby także po powrocie sieci
                s.src_url = if full { url } else { String::new() };
            });
            with_window(|w| {
                render_art(w);
                sharpen(w);
            });
            if lost {
                covers::later(move || {
                    let same = ST.with(|s| {
                        let mut s = s.borrow_mut();
                        let same = s.gen == gen;
                        if same {
                            // pod tym adresem może już stać mniejsza okładka z pamięci
                            (s.src_url, s.sharp) = (String::new(), 0);
                        }
                        same
                    });
                    if same {
                        with_window(reload_art);
                    }
                });
            }
        });
    });
}

/// „Plakat” i scena: gdy okładka jest większa niż zwykłe 544 px, dociąga ją w 1080 px i podmienia rozmytą.
fn sharpen(w: &AppWindow) {
    let k = scale(w);
    let ask = ST.with(|s| {
        let mut s = s.borrow_mut();
        let small = s.src.as_ref().is_some_and(|i| i.size.0.min(i.size.1) <= ART_PX);
        let asked = s.sharp == s.gen || s.src_url.is_empty();
        if asked || !small || s.art[0].max(s.art[1]) * k <= ART_PX as f32 || !big_art() {
            return None;
        }
        s.sharp = s.gen;
        Some((covers::sharper(&s.src_url), s.gen))
    });
    let Some((url, gen)) = ask else { return };
    zp::rt::spawn(async move {
        let Ok(bytes) = cover_cache::get(POSTER_PX, url).await else { return };
        let Some(img) = Cover::new(bytes) else { return };
        let _ = slint::invoke_from_event_loop(move || {
            let fresh = ST.with(|s| {
                let mut s = s.borrow_mut();
                let bigger = s.gen == gen && s.src.as_ref().is_some_and(|old| img.size.0 > old.size.0);
                if bigger {
                    s.src = Some(Arc::new(img));
                }
                bigger
            });
            if fresh {
                with_window(render_art);
            }
        });
    });
}

/// Okładka w pikselach ekranu i poświata w ćwierci rozdzielczości, liczone poza wątkiem UI.
fn render_art(w: &AppWindow) {
    let (src, art, url) = ST.with(|s| {
        let s = s.borrow();
        (s.src.clone(), s.art, s.src_url.clone())
    });
    let Some(src) = src.filter(|_| art[0] >= 1.0 && art[1] >= 1.0) else {
        return backdrop(w);
    };
    // na scenie okładka i barwy zmieniają się w tej samej klatce, więc liczą się razem
    let scene = crate::cinema::stage() && stale_scene().is_some();
    if !scene {
        backdrop(w);
    }
    let k = scale(w);
    let max = if big_art() { POSTER_PX } else { ART_PX } as f32;
    let fit = (max / (art[0].max(art[1]) * k)).min(1.0);
    let [pw, ph] = art.map(|v| (v * k * fit).round().max(1.0) as u32);
    let gw = (art[0] * 0.84 * k * GLOW_RES).round().max(1.0) as u32;
    let gh = (art[1] * 0.86 * k * GLOW_RES).round().max(1.0) as u32;
    let sigma = GLOW_BLUR * k * GLOW_RES;
    let pad = (3.0 * sigma).ceil() as u32;
    zp::rt::spawn_blocking(move || {
        let src = src.open();
        let art_img = covers::fit_img(&src, pw, ph, 1.0)
            .map(|i| SharedPixelBuffer::clone_from_slice(i.as_raw(), pw, ph));
        let glow = covers::glow(&src, gw, gh, 0.3, pad, sigma);
        let q = (pw / 4).max(1);
        let soft = covers::soft(&src, q, 6.0 * q as f32 / art[0]);
        let scene = scene.then(|| covers::stage(&src)).flatten();
        let _ = slint::invoke_from_event_loop(move || {
            // po adresie, nie po numerze utworu: następny z tego samego albumu nie liczy okładki od nowa
            if ST.with(|s| s.borrow().src_url != url) {
                return;
            }
            let new = ST.with(|s| std::mem::replace(&mut s.borrow_mut().shown, url.clone()) != url);
            let all = scene.is_some();
            let put = move |w: &AppWindow| {
                let p = w.global::<Playing>();
                if ST.with(|s| s.borrow().shown != url) {
                    return;
                }
                if let Some(b) = scene {
                    p.set_stage(Image::from_rgb8(b));
                    p.set_has_stage(true);
                }
                p.set_has_art(art_img.is_some());
                if let Some(b) = art_img {
                    p.set_art(Image::from_rgb8(b));
                }
                if let Some(b) = soft {
                    p.set_soft(Image::from_rgb8(b));
                }
                p.set_has_glow(glow.is_some());
                if let Some(g) = glow {
                    p.set_glow(Image::from_rgba8(g));
                }
                p.set_glow_pad(pad as f32 / (k * GLOW_RES));
            };
            with_window(|w| if new { melt(w, all, put) } else { put(w) });
        });
    });
}

/// Zmiana utworu: poprzednia okładka, a na scenie całe okno, gaśnie nad nową klatką.
fn melt(w: &AppWindow, all: bool, put: impl FnOnce(&AppWindow) + 'static) {
    let p = w.global::<Playing>();
    if w.global::<Nav>().get_tab() != "player" || !p.get_has_art() || p.get_video_shown() || w.global::<crate::ui::Fly>().get_on() {
        return put(w);
    }
    let size = w.window().size().to_logical(scale(w));
    // poświata i cień wychodzą poza okładkę
    let m = 32.0;
    let area = match all {
        true => [0.0, 0.0, size.width, size.height],
        false => [p.get_art_x() - m, p.get_art_y() - m, p.get_art_w() + 2.0 * m, p.get_art_h() + 2.0 * m],
    };
    crate::veil::under(w, area, crate::veil::Kind::Melt, put);
}

/// Tytuł łamie się i mierzy czcionką okna, więc liczy się od nowa także po zmianie stylu albo czcionki.
pub fn retitle(w: &AppWindow) {
    title_lines(w);
    spine(w);
}

/// Napis na grzbiecie („Półka”): tytuł zmniejszany do długości grzbietu, potem w dwóch wierszach, i wykonawca pod nim.
fn spine(w: &AppWindow) {
    let [len, thick] = ST.with(|s| s.borrow().spine);
    if layout() != "shelf" || len < 40.0 || thick < 40.0 {
        return;
    }
    let k = scale(w);
    let p = match crate::paint::Painter::new(k) {
        Ok(p) => p,
        Err(e) => return zp::diag::warn(format!("[app] spine: {e}")),
    };
    let theme = w.global::<crate::ui::Theme>();
    let (track, night) = (headless::current_track(), theme.get_night());
    let title = track["title"].as_str().unwrap_or("").trim();
    let t = &p.tile;
    t.set_family(theme.get_font());
    t.set_lhf(1.0);
    t.set_wrap_width(len);
    let write = |text: &str, fs: f32, weight: i32, ink: slint::Color| {
        t.set_tracking(-0.02);
        t.set_font_size(fs);
        t.set_weight(weight);
        t.set_ink(ink);
        let wide = |s: &str| {
            t.set_text(s.into());
            t.get_text_width()
        };
        // jeden wiersz, a gdy mimo mniejszych liter się nie mieści, dwa
        let lines = clamp_lines(crate::home::even(crate::home::wrap(text, len, wide), wide), 2);
        t.set_text(lines.join("\n").into());
        p.snapshot(len, t.get_text_height())
    };
    t.set_weight(theme.get_fw_heavy());
    t.set_tracking(-0.02);
    let big = thick * 0.32;
    t.set_font_size(big);
    t.set_text(title.into());
    let fs = spine_size(big, t.get_text_width(), len);
    let name = write(title, fs, theme.get_fw_heavy(), night.text);
    let who = write(track["artist"].as_str().unwrap_or(""), (fs * 0.5).max(13.0), theme.get_fw_semi(), night.soft);
    let (tw, th) = ((len * k).round() as i32, (thick * k).round() as i32);
    let gap = (fs * 0.12 * k).round() as i32;
    let top = ((th - name.h - gap - who.h) / 2).max(0);
    let flat = crate::paint::compose(&[(&name, top), (&who, top + name.h + gap)], tw, th);
    w.global::<Playing>().set_spine(crate::paint::image(&turned(&flat)));
}

/// Rozmiar tytułu, przy którym mieści się w długości grzbietu, ale nie mniej niż 60% pełnego.
fn spine_size(big: f32, wide: f32, len: f32) -> f32 {
    big * (len / wide.max(1.0) * 0.99).clamp(0.6, 1.0)
}

/// Kafelek obrócony o 90° w lewo: czyta się go od dołu do góry.
fn turned(t: &crate::paint::Tile) -> crate::paint::Tile {
    let at = |x: i32, y: i32| t.px[(x * t.w + t.w - 1 - y) as usize];
    let px = (0..t.w).flat_map(|y| (0..t.h).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect();
    crate::paint::Tile { px, w: t.h, h: t.w }
}

fn title_lines(w: &AppWindow) {
    let (meta, fs) = ST.with(|s| (s.borrow().meta, s.borrow().title_fs));
    if meta <= 0.0 || fs <= 0.0 {
        return;
    }
    let track = headless::current_track();
    let title = track["title"].as_str().unwrap_or("");
    crate::home::head_probe(w, fs, 800, -0.03 * fs);
    let measure = |t: &str| {
        w.set_probe_text(t.into());
        w.get_probe_w()
    };
    let lines = crate::home::even(crate::home::wrap(title, meta, measure), measure);
    w.set_probe_head(false);
    let lines: Vec<slint::SharedString> =
        clamp_lines(lines, 2).into_iter().map(Into::into).collect();
    w.global::<Playing>()
        .set_title_lines(ModelRc::new(VecModel::from(lines)));
}

/// Półki z YouTube („Szybkie typy”, „Powiązane”) nie podają długości utworów, więc kolejka dopytuje o nie sama.
pub fn lengths() {
    let missing: Vec<String> = ASKED.with_borrow(|asked| {
        headless::with_queue(|q, i| {
            let (played, ahead) = q.split_at(i.min(q.len()));
            let bare = ahead.iter().chain(played).filter(|t| t["durationSec"].as_f64().unwrap_or(0.0) <= 0.0);
            let ids = bare.filter_map(|t| t["id"].as_str()).filter(|id| video_id(id) && !asked.contains(*id));
            ids.take(UP_NEXT).map(String::from).collect()
        })
    });
    if missing.is_empty() {
        return;
    }
    // pytanie nie konkuruje ze startem utworu, a seria zmian kolejki daje jedno
    ASK.with(|t| {
        t.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(1500), move || {
            let ids = missing.clone();
            zp::rt::spawn(async move {
                let Ok(got) = zp::innertube::tracks_by_id_native(ids.clone()).await else { return };
                let _ = slint::invoke_from_event_loop(move || {
                    // YouTube pomija utwory, których nie zna; o nie też nie pyta się drugi raz
                    ASKED.with_borrow_mut(|asked| asked.extend(ids));
                    headless::set_lengths(&got);
                });
            });
        });
    });
}

fn up_next(w: &AppWindow) {
    lengths();
    let (index, tracks) = headless::upcoming(UP_NEXT);
    let urls: Vec<String> = tracks.iter().map(|t| covers::url(t, Size::Small)).collect();
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.index = index;
        s.up_urls = urls;
        s.prune_thumbs();
    });
    let rows: Vec<UpRow> = tracks.iter().map(|t| up_row(w, t)).collect();
    UP.with(|m| renew(m, rows));
}

/// Kolejka zwykle przesuwa się o jeden utwór, a budowanie wszystkich wierszy od nowa zabierało klatkę.
fn renew(m: &VecModel<UpRow>, rows: Vec<UpRow>) {
    let first = rows.first().map(|r| r.id.clone());
    let gone = (0..m.row_count()).find(|&i| m.row_data(i).map(|r| r.id) == first);
    (0..gone.unwrap_or(0)).for_each(|_| drop(m.remove(0)));
    crate::explore::put(m, rows);
}

/// Wiersz „Następne”; brakującą miniaturę dociąga w tle.
fn up_row(w: &AppWindow, t: &Value) -> UpRow {
    let url = covers::url(t, Size::Small);
    let cover = ST.with(|s| s.borrow().thumbs.get(&url).cloned());
    if cover.is_none() {
        fetch_thumb(url, (44.0 * scale(w)).round() as u32);
    }
    UpRow {
        id: t["id"].as_str().unwrap_or("").into(),
        title: t["title"].as_str().unwrap_or("").into(),
        artist: t["artist"].as_str().unwrap_or("").into(),
        time: time(
            t["durationSec"]
                .as_f64()
                .or(t["duration"].as_f64())
                .unwrap_or(0.0),
        )
        .into(),
        explicit: t["explicit"].as_bool().unwrap_or(false),
        has_cover: cover.is_some(),
        cover: cover.unwrap_or_default(),
        round: matches!(t["type"].as_str(), Some("artist" | "profile")),
    }
}

/// Pobiera przy otwartej zakładce; gotowy wynik dla tego samego utworu zostaje.
fn related(w: &AppWindow) {
    let p = w.global::<Playing>();
    let id = ST.with(|s| s.borrow().id.clone());
    if p.get_tab() != "related" || id.is_empty() {
        return;
    }
    let same = ST.with(|s| s.borrow().rel_id == id);
    if same && p.get_rel_state() != REL_FAILED {
        return;
    }
    let gen = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.rel_id = id.clone();
        s.rel_gen += 1;
        s.rel.clear();
        s.rel_at.clear();
        s.rel_urls.clear();
        s.rel_gen
    });
    REL.with(|m| m.set_vec(Vec::new()));
    p.set_about("".into());
    // plik z dysku nie ma powiązanych w YouTube Music
    if !video_id(&id) {
        p.set_rel_state(REL_READY);
        return;
    }
    p.set_rel_state(REL_LOADING);
    zp::rt::spawn(async move {
        let res = zp::innertube::related_native(id).await;
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|s| s.borrow().rel_gen) == gen {
                with_window(|w| show_related(w, res.ok()));
            }
        });
    });
}

fn show_related(w: &AppWindow, data: Option<Value>) {
    let p = w.global::<Playing>();
    let Some(data) = data else {
        p.set_rel_state(REL_FAILED);
        return;
    };
    let rel: Vec<(String, Vec<Value>)> = data["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            let items = s["items"].as_array().cloned().unwrap_or_default();
            (s["title"].as_str().unwrap_or("").to_string(), items)
        })
        .filter(|(_, items)| !items.is_empty())
        .collect();
    let at: Vec<(usize, usize)> = rel
        .iter()
        .enumerate()
        .flat_map(|(si, (_, items))| (0..items.len().min(REL_PER_SECTION)).map(move |j| (si, j)))
        .collect();
    let rows: Vec<RelRow> = at
        .iter()
        .map(|&(si, j)| RelRow {
            head: if j == 0 {
                rel[si].0.as_str().into()
            } else {
                "".into()
            },
            first: si == 0,
            item: up_row(w, &rel[si].1[j]),
        })
        .collect();
    let urls = at
        .iter()
        .map(|&(si, j)| covers::url(&rel[si].1[j], Size::Small))
        .collect();
    ST.with(|s| {
        let mut s = s.borrow_mut();
        (s.rel, s.rel_at, s.rel_urls) = (rel, at, urls);
        s.prune_thumbs();
    });
    REL.with(|m| m.set_vec(rows));
    p.set_about(data["about"].as_str().unwrap_or("").into());
    p.set_rel_state(REL_READY);
}

fn fetch_thumb(url: String, px: u32) {
    zp::rt::spawn(async move {
        let (bytes, lost) = covers::get(covers::cache_px(px), url.clone()).await;
        let fitted = move || {
            let fit = bytes.and_then(|b| covers::fit(&b, px, px, 1.0));
            fit.unwrap_or_else(|| covers::stub(px, px))
        };
        let Ok(buf) = zp::rt::heavy(fitted).await else {
            return;
        };
        let _ = slint::invoke_from_event_loop(move || {
            let img = Image::from_rgb8(buf);
            ST.with(|s| s.borrow_mut().thumbs.insert(url.clone(), img.clone()));
            let (up, rel) = ST.with(|s| {
                let s = s.borrow();
                let at = |urls: &[String]| -> Vec<usize> {
                    (0..urls.len()).filter(|&i| urls[i] == url).collect()
                };
                (at(&s.up_urls), at(&s.rel_urls))
            });
            UP.with(|m| {
                for i in up {
                    if let Some(mut r) = m.row_data(i) {
                        (r.cover, r.has_cover) = (img.clone(), true);
                        m.set_row_data(i, r);
                    }
                }
            });
            REL.with(|m| {
                for i in rel {
                    if let Some(mut r) = m.row_data(i) {
                        (r.item.cover, r.item.has_cover) = (img.clone(), true);
                        m.set_row_data(i, r);
                    }
                }
            });
            if lost {
                covers::later(move || {
                    if ST.with(|s| s.borrow().up_urls.contains(&url) || s.borrow().rel_urls.contains(&url)) {
                        fetch_thumb(url, px);
                    }
                });
            }
        });
    });
}

/// Przycisk w pasku i okładka otwierają widok; drugi klik w przycisk wraca tam, skąd przyszliśmy.
pub fn open(w: &AppWindow) {
    let nav = w.global::<Nav>();
    if nav.get_tab() != "player" {
        w.global::<Playing>().set_settling(true);
        let done = || with_window(|w| w.global::<Playing>().set_settling(false));
        slint::Timer::single_shot(std::time::Duration::from_millis(450), done);
    }
    nav.invoke_go("player".into());
}

pub fn toggle(w: &AppWindow) {
    let nav = w.global::<Nav>();
    if nav.get_tab() != "player" {
        return nav.invoke_go("player".into());
    }
    // na zdjęciu znikającej strony zostałaby druga okładka, więc najpierw jedna klatka bez niej
    #[cfg(windows)]
    if let Some((at, radius)) = crate::flight::spot(w).filter(|_| crate::flight::returns(w)) {
        if LEAVING.replace(true) {
            return;
        }
        crate::flight::hold(w, at, radius);
        let go = || {
            if LEAVING.replace(false) {
                with_window(leave);
            }
        };
        if let Some(h) = crate::chrome::hwnd_of(w) {
            i_slint_backend_winit::after_frame(h.0 as isize, move || slint::Timer::single_shot(Default::default(), go));
        }
        w.window().request_redraw();
        // zasłonięte okno nie rysuje klatek
        return slint::Timer::single_shot(std::time::Duration::from_millis(60), go);
    }
    leave(w);
}

fn leave(w: &AppWindow) {
    let nav = w.global::<Nav>();
    if nav.get_tab() != "player" {
        return;
    }
    // „Kino” nie ma paska bocznego, więc bez historii nie byłoby stąd wyjścia
    nav.invoke_go(if nav.get_can_back() { "back" } else { "home" }.into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_kept_as_a_file_opens_in_its_size() {
        let mut png = std::io::Cursor::new(Vec::new());
        RgbImage::from_pixel(30, 20, image::Rgb([9, 8, 7])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let c = Cover::new(png.into_inner()).unwrap();
        assert_eq!((c.size, c.open().dimensions(), c.open().get_pixel(3, 3).0), ((30, 20), (30, 20), [9, 8, 7]));
        assert!(Cover::new(b"<html>".to_vec()).is_none());
        assert_eq!(Cover::none().open().dimensions(), (240, 240));
    }

    #[test]
    fn title_keeps_two_lines_and_times_read_like_the_web() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(clamp_lines(l(&["a b", "c", "d e"]), 2), l(&["a b", "c…"]));
        assert_eq!(clamp_lines(l(&["a"]), 2), l(&["a"]));
        assert_eq!(time(125.9), "2:05");
        assert_eq!(time(3725.0), "1:02:05");
        assert_eq!(time(0.0), "");
        assert!(video_id("K4DyBUG242c"));
        assert!(!video_id("abcdefghijL") && !video_id("abcdefghijS"));
    }

    #[test]
    fn the_spine_reads_upwards_and_shrinks_long_titles() {
        let t = crate::paint::Tile { px: vec![1, 2, 3, 4, 5, 6], w: 3, h: 2 };
        let r = turned(&t);
        assert_eq!((r.w, r.h, r.px), (2, 3, vec![3, 6, 2, 5, 1, 4]));
        assert_eq!(spine_size(40.0, 100.0, 300.0), 40.0);
        assert!((spine_size(40.0, 400.0, 300.0) - 29.7).abs() < 0.01);
        assert_eq!(spine_size(40.0, 4000.0, 300.0), 24.0);
    }

    #[test]
    fn the_format_badge_names_only_lossless_sound() {
        let badge = |f, lang| format_badge(f, lang);
        assert_eq!(badge(Some(("flac", 96_000, 24)), "pl"), "FLAC 24/96");
        assert_eq!(badge(Some(("flac", 44_100, 16)), "pl"), "FLAC 16/44,1");
        assert_eq!(badge(Some(("pcm_s16le", 44_100, 16)), "en"), "WAV 16/44.1");
        assert_eq!(badge(Some(("opus", 48_000, 0)), "pl"), "");
        assert_eq!(badge(None, "pl"), "");
    }
}
