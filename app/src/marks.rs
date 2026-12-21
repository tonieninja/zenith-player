// Rozdziały z opisu i „najczęściej odtwarzane” w pasku postępu: marks.ts, ProgressMarks.tsx i chapterJump.
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Now};
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use zenith_player_lib::marks::Marks;
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp};

const KEEP: usize = 60;
// pytanie idzie dopiero, gdy utwór chwilę gra i okno widać
const WAIT: Duration = Duration::from_millis(1500);

#[derive(Default)]
struct St {
    known: Vec<(String, Rc<Marks>)>,
    id: String,
    since: Option<Instant>,
    asked: bool,
    // znaczniki w pasku oraz długość i szerokość toru w pikselach, dla których je policzono
    shown: Option<(Rc<Marks>, f64, u32)>,
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
}

/// heatPath w pikselach: gładka linia z zerem na dole jako biała maska; kolor i krycie nadaje Slint.
fn heat_mask(heat: &[(f64, f64)], d: f64, pw: u32, ph: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    use resvg::tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};
    let p: Vec<(f32, f32)> = heat.iter().map(|(t, v)| ((t / d * 100.0) as f32, (100.0 - v * 100.0) as f32)).collect();
    if p.len() < 2 || d <= 0.0 {
        return None;
    }
    let mut b = PathBuilder::new();
    b.move_to(0.0, 100.0);
    b.line_to(p[0].0, p[0].1);
    for w in p.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        b.quad_to(x0, y0, (x0 + x1) / 2.0, (y0 + y1) / 2.0);
    }
    b.line_to(100.0, p[p.len() - 1].1);
    b.line_to(100.0, 100.0);
    b.close();
    let path = b.finish()?;
    let mut map = Pixmap::new(pw, ph)?;
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    let k = Transform::from_scale(pw as f32 / 100.0, ph as f32 / 100.0);
    map.fill_path(&path, &paint, FillRule::Winding, k, None);
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(pw, ph);
    for (o, px) in buf.make_mut_slice().iter_mut().zip(map.pixels()) {
        *o = Rgba8Pixel::new(255, 255, 255, px.alpha());
    }
    Some(buf)
}

/// Wołane z każdym odświeżeniem paska; sieć tylko raz na utwór.
pub fn sync(w: &AppWindow, id: &str, d: f64) {
    let ask_now = ST.with(|st| {
        let mut st = st.borrow_mut();
        if st.id != id {
            st.id = id.to_string();
            st.since = Some(Instant::now());
            st.asked = false;
            if st.shown.take().is_some() {
                let now = w.global::<Now>();
                now.set_chapters(ModelRc::default());
                now.set_has_heat(false);
                now.set_heat(Image::default());
            }
        }
        let had = st.known.iter().find(|(k, _)| k == id).map(|(_, m)| m.clone());
        match had {
            Some(m) => {
                let pw = (w.global::<Now>().get_track_w() * w.window().scale_factor()).round() as u32;
                let fresh = st.shown.as_ref().is_none_or(|(s, sd, sw)| !Rc::ptr_eq(s, &m) || *sd != d || *sw != pw);
                if d > 0.0 && pw > 0 && fresh {
                    show(w, &m, d, pw);
                    st.shown = Some((m, d, pw));
                }
                false
            }
            None => {
                let due = st.since.is_some_and(|t| t.elapsed() >= WAIT);
                let go = !st.asked && !id.is_empty() && due && crate::engine::visible();
                st.asked |= go;
                go
            }
        }
    });
    if ask_now {
        ask(id.to_string());
    }
}

fn show(w: &AppWindow, m: &Marks, d: f64, pw: u32) {
    let ticks: Vec<f32> = m.chapters.iter().filter(|c| c.t > 0.0 && c.t < d).map(|c| (c.t / d) as f32).collect();
    let now = w.global::<Now>();
    now.set_chapters(ModelRc::new(VecModel::from(ticks)));
    let ph = (15.0 * w.window().scale_factor()).round().max(1.0) as u32;
    let mask = heat_mask(&m.heat, d, pw, ph);
    now.set_has_heat(mask.is_some());
    now.set_heat(mask.map(Image::from_rgba8).unwrap_or_default());
}

fn ask(id: String) {
    let task = zp::rt::spawn(zp::marks::track_marks(id.clone()));
    let _ = slint::spawn_local(async move {
        // bez rozdziałów (plik lokalny, błąd sieci) pasek zostaje czysty, jak w wersji webowej
        let Ok(Ok(m)) = task.await else { return };
        ST.with(|st| {
            let mut st = st.borrow_mut();
            st.known.push((id, Rc::new(m)));
            if st.known.len() > KEEP {
                st.known.remove(0);
            }
        });
    });
}

/// Znaczniki bieżącego utworu; bez paska (okno do 768 px) nic nie jest narysowane, a skoki i tak działają.
fn chapters() -> Option<Rc<Marks>> {
    ST.with(|st| {
        let st = st.borrow();
        st.known.iter().find(|(id, _)| *id == st.id).map(|(_, m)| m.clone())
    })
}

/// chapterAt: rozdział, w którym leży sekunda `t`.
fn title_at(m: &Marks, t: f64) -> String {
    m.chapters.iter().rfind(|c| c.t <= t + 0.05).map(|c| c.title.clone()).unwrap_or_default()
}

/// chapterJump: dalej to pierwszy rozdział po chwili obecnej; wstecz w trakcie rozdziału wraca na jego początek.
fn target(m: &Marks, t: f64, next: bool) -> Option<(f64, String)> {
    let c = if next {
        m.chapters.iter().find(|c| c.t > t + 0.5)
    } else {
        m.chapters.iter().rfind(|c| c.t < t - 3.0)
    };
    c.map(|c| (c.t, c.title.clone()))
}

pub fn jump(next: bool) {
    let Some(m) = chapters() else { return };
    let t = headless::shown_position(&headless::shown_snapshot());
    let Some((to, title)) = target(&m, t, next) else { return };
    headless::action(&format!("seek:{to}"));
    crate::player::poke();
    toast::push_for(&title, Tone::Info, 2000);
}

pub fn install(w: &AppWindow) {
    w.global::<Now>()
        .on_chapter_at(|t| chapters().map(|m| title_at(&m, t as f64)).unwrap_or_default().into());
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenith_player_lib::marks::Chapter;

    #[test]
    fn chapters_jump_like_chapter_jump_and_heat_fills_from_the_bottom() {
        let ch = |t: f64, title: &str| Chapter { t, title: title.into() };
        let m = Marks { chapters: vec![ch(0.0, "Intro"), ch(60.0, "Verse"), ch(120.0, "Outro")], heat: vec![] };
        assert_eq!(target(&m, 59.8, true).map(|x| x.1), Some("Outro".into()));
        assert_eq!(target(&m, 62.0, false).map(|x| x.1), Some("Intro".into()));
        assert_eq!(target(&m, 64.0, false).map(|x| x.1), Some("Verse".into()));
        assert_eq!(target(&m, 121.0, true), None);
        assert_eq!(title_at(&m, 59.96), "Verse");
        let mask = heat_mask(&[(0.0, 0.5), (100.0, 1.0)], 100.0, 100, 100).expect("maska");
        let a = |x: usize, y: usize| mask.as_slice()[y * 100 + x].a;
        // lewa krawędź od połowy w dół, prawa cała; nad krzywą pusto
        assert_eq!((a(1, 99), a(1, 60), a(1, 30)), (255, 255, 0));
        assert_eq!(a(98, 5), 255);
        assert!(heat_mask(&[(0.0, 0.5)], 100.0, 100, 100).is_none());
    }
}
