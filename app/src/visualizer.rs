// Słupki widma pod widokiem odtwarzacza: 48 pasm z silnika, tylko gdy je widać.
use crate::ui::{AppWindow, Nav, Now, Playing, Theme, Vis};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use zenith_player_lib::native_audio::vis::{spectrum, BANDS};

const PER_DB: f32 = 255.0 / 80.0;
// muzyka słabnie ku górze o ok. 3 dB na oktawę; bez tego ruszałby się tylko bas
const TILT: f32 = 3.0 * 8.643_856 * PER_DB / BANDS as f32;
const RANGE: f32 = 42.0 * PER_DB;

/// Widmo 30 razy na sekundę wystarcza, a między odczytami słupki prowadzi kompozytor w tempie ekranu.
const EVERY: Duration = Duration::from_millis(33);

struct Levels {
    bars: [f32; BANDS],
    peak: f32,
}

impl Levels {
    const fn new() -> Self {
        Self { bars: [0.0; BANDS], peak: RANGE }
    }

    /// Wysokości 0–1 względem ostatniego szczytu; false, gdy wszystko już opadło.
    fn step(&mut self, raw: Option<&[u8; BANDS]>, dt: f32) -> bool {
        let level = |i: usize| raw.map_or(0.0, |r| f32::from(r[i]) + if r[i] > 0 { TILT * i as f32 } else { 0.0 });
        let top = (0..BANDS).map(level).fold(RANGE, f32::max);
        self.peak = top.max(self.peak - 6.0 * PER_DB * dt);
        for (i, bar) in self.bars.iter_mut().enumerate() {
            // kwadrat rozciąga różnice: bez niego prawie cała muzyka stoi w górnej połowie
            let want = (1.0 - (self.peak - level(i)) / RANGE).max(0.0).powi(2);
            *bar = if want > *bar {
                *bar + (want - *bar) * (1.0 - (-dt / 0.035).exp())
            } else {
                want.max(*bar - 1.5 * dt)
            };
        }
        self.bars.iter().any(|b| *b > 0.001)
    }
}

thread_local! {
    static LEVELS: RefCell<Levels> = const { RefCell::new(Levels::new()) };
    static BARS: Rc<VecModel<f32>> = Rc::new(VecModel::from(vec![0.0; BANDS]));
    static TIMER: slint::Timer = slint::Timer::default();
    static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
    // przełącznik z ostatniego `refresh`: odczyt z bazy w każdym takcie zajmował 0,8% rdzenia
    static ON: Cell<bool> = const { Cell::new(false) };
}

fn wanted(w: &AppWindow) -> bool {
    // teledysk na całym ekranie zasłania tło widoku
    let covered = w.global::<Theme>().get_cinema() && w.global::<Playing>().get_video_shown();
    ON.get()
        && w.global::<Nav>().get_tab() == "player"
        && !covered
        && crate::engine::visible()
}

/// Wołane przy zmianie strony, odtwarzania i ustawienia; zegar chodzi tylko, póki jest co rysować.
pub fn refresh(w: &AppWindow) {
    ON.set(crate::settings::plugin_on("visualizer"));
    let v = w.global::<Vis>();
    v.set_size(crate::plugin_opts::level("visualizer:height") as f32 / 100.0);
    let on = wanted(w);
    if v.get_on() != on {
        v.set_on(on);
        if !on {
            rail::clear();
            v.set_bars(ModelRc::default());
        }
    }
    let now = w.global::<Now>();
    if !on || !now.get_playing() || now.get_casting() || TIMER.with(slint::Timer::running) {
        return;
    }
    LAST.set(None);
    let weak = w.as_weak();
    TIMER.with(|t| {
        t.start(slint::TimerMode::Repeated, EVERY, move || {
            if weak.upgrade().is_none_or(|w| !tick(&w)) {
                TIMER.with(slint::Timer::stop);
            }
        })
    });
}

fn tick(w: &AppWindow) -> bool {
    if !wanted(w) {
        refresh(w);
        return false;
    }
    let dt = LAST.replace(Some(Instant::now())).map_or(0.033, |t| t.elapsed().as_secs_f32().min(0.1));
    let now = w.global::<Now>();
    let playing = now.get_playing() && !now.get_casting();
    let raw = playing.then(spectrum);
    let (bars, moving) = LEVELS.with_borrow_mut(|l| {
        let moving = l.step(raw.as_ref(), dt);
        (l.bars, moving)
    });
    if !rail::show(w, &bars) {
        draw(w, &bars);
    }
    playing || moving
}

/// Bez kompozytora słupki rysuje samo okno.
fn draw(w: &AppWindow, bars: &[f32; BANDS]) {
    let v = w.global::<Vis>();
    if v.get_bars().row_count() == 0 {
        v.set_bars(ModelRc::from(BARS.with(Rc::clone)));
    }
    BARS.with(|m| {
        for (i, b) in bars.iter().enumerate() {
            // słupek, który stoi, nie brudzi obrazu
            if m.row_data(i).is_some_and(|old| (old - b).abs() > 0.004) {
                m.set_row_data(i, *b);
            }
        }
    });
}

#[cfg(not(windows))]
mod rail {
    pub fn show(_: &crate::ui::AppWindow, _: &[f32; super::BANDS]) -> bool {
        false
    }
    pub fn clear() {}
}

// Rysowanie 48 słupków w oknie kosztowało 23% rdzenia, bo pod nimi leży cały widok; tu zmienia się samo przycięcie.
#[cfg(windows)]
mod rail {
    use super::BANDS;
    use crate::layers::motion::{Ease, Step};
    use crate::layers::windows::{existing, shared, Node, TopClip};
    use crate::ui::{AppWindow, Theme, Vis};
    use slint::ComponentHandle;
    use std::cell::RefCell;

    struct Rail {
        // słupki przed grupą, bo węzeł odpina się od rodzica, póki ten żyje
        bars: Vec<(TopClip, Node)>,
        // góra każdego słupka po ostatnim ruchu
        tops: [f32; BANDS],
        group: Node,
        key: Key,
    }

    #[derive(Clone, Copy, PartialEq)]
    struct Key {
        area: [f32; 4],
        alpha: f32,
        color: slint::Color,
        flipped: bool,
    }

    thread_local! {
        static R: RefCell<Option<Rail>> = const { RefCell::new(None) };
    }

    /// Jeden słupek na całą wysokość pola z maską: przezroczysty u góry, pełny od 70% wysokości.
    pub(super) fn texture(w: usize, h: usize, c: slint::Color) -> Vec<u32> {
        let row = |y: usize| {
            let a = ((y as f32 + 0.5) / h as f32 / 0.7).min(1.0);
            let ch = |v: u8| (f32::from(v) * a).round() as u8;
            u32::from_be_bytes([(a * 255.0).round() as u8, ch(c.red()), ch(c.green()), ch(c.blue())])
        };
        (0..h).flat_map(|y| std::iter::repeat_n(row(y), w)).collect()
    }

    fn build(w: &AppWindow, key: Key) -> windows::core::Result<Rail> {
        let owner = crate::chrome::hwnd_of(w).ok_or_else(windows::core::Error::from_thread)?;
        let comp = shared(owner)?;
        let [x, y, wd, h] = key.area;
        let step = wd / BANDS as f32;
        let bar = (step * 0.62).max(2.0).round();
        let group = comp.group(None)?;
        group.set_opacity(key.alpha)?;
        let px = texture(bar as usize, h as usize, key.color);
        let mut bars: Vec<(TopClip, Node)> = Vec::with_capacity(BANDS);
        for i in 0..BANDS {
            let node = match bars.first() {
                None => comp.layer(owner, Some(&group), &px, bar as i32, h as i32)?,
                Some((_, first)) => comp.alias(&group, first, None)?,
            };
            let left = x + i as f32 * step + (step - bar) / 2.0;
            node.place(crate::layers::flip_x(w.window(), left, bar).round(), y)?;
            bars.push((comp.clip_top(&node, bar, h, bar / 3.0)?, node));
        }
        Ok(Rail { bars, tops: [h; BANDS], group, key })
    }

    /// Pokazuje wysokości słupków; false, gdy kompozytora nie ma i trzeba je narysować w oknie.
    pub fn show(w: &AppWindow, bars: &[f32; BANDS]) -> bool {
        let v = w.global::<Vis>();
        let k = w.window().scale_factor();
        let area = [v.get_x(), v.get_y(), v.get_w(), v.get_h()].map(|p| (p * k).round());
        if area[2] < 96.0 || area[3] < 1.0 {
            // bez miejsca słupków nie ma, a te z większego pola zostałyby na wierzchu
            clear();
            return true;
        }
        let key = Key {
            area,
            alpha: v.get_alpha(),
            // na barwach z okładki akcent aplikacji byłby obcy, jak w poświacie tekstu
            color: match crate::cinema::stage() {
                true => w.global::<Theme>().get_ink(),
                false => w.global::<Theme>().get_accent_1(),
            },
            flipped: i_slint_core::mirrored(),
        };
        let res = R.with_borrow_mut(|r| -> windows::core::Result<()> {
            if r.as_ref().is_none_or(|r| r.key != key) {
                *r = None;
                *r = Some(build(w, key)?);
            }
            let (Some(rail), Some(comp)) = (r.as_mut(), existing()) else { return Ok(()) };
            for (((clip, _), b), was) in rail.bars.iter().zip(bars).zip(&mut rail.tops) {
                let to = area[3] * (1.0 - b);
                if (to - *was).abs() >= 0.2 {
                    let step = Step { at: 0.0, secs: super::EVERY.as_secs_f64(), from: *was, to, ease: Ease::Linear };
                    clip.glide(&comp.motion(&[step])?)?;
                    *was = to;
                }
            }
            rail.group.set_opacity(key.alpha)?;
            comp.commit()
        });
        res.is_ok()
    }

    pub fn clear() {
        if R.with_borrow_mut(Option::take).is_some() {
            existing().map(|c| c.commit());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_rise_fast_fall_slowly_and_settle() {
        let mut l = Levels::new();
        let mut raw = [0u8; BANDS];
        raw[4] = 200;
        assert!(l.step(Some(&raw), 0.1));
        let up = l.bars[4];
        assert!(up > 0.8, "{up}");
        assert!(l.bars[20] < 0.001);
        assert!(l.step(None, 0.1));
        assert!((up - l.bars[4] - 0.15).abs() < 0.01);
        assert!(!(0..20).fold(true, |_, _| l.step(None, 0.1)));
    }

    #[cfg(windows)]
    #[test]
    fn the_mask_is_clear_on_top_and_solid_below() {
        let px = super::rail::texture(2, 100, slint::Color::from_rgb_u8(255, 0, 128));
        assert_eq!(px.len(), 200);
        assert!(px[0] >> 24 < 4);
        assert_eq!(px[199], 0xffff_0080);
        assert_eq!(px[100] >> 24, px[101] >> 24);
    }
}
