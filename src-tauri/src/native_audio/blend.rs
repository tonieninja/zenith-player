//! Przenikanie według głośności: gdzie zejść z wychodzącego utworu i jak szybko wpuścić następny.
use std::f64::consts::FRAC_PI_2;

const STEP: f64 = 0.1;
/// Tyle sekund od końca i od początku utworu wystarcza, żeby znaleźć jego głośne miejsca.
pub const SPAN: f64 = 40.0;
pub const INTRO: f64 = 30.0;
// ciszej niż 9 dB pod głośnymi miejscami przejście brzmi jak przerwa
const QUIET_DB: f64 = -9.0;
// ile dziury jest warta sekunda uciętej końcówki, na każdy dB ponad -20
const LOST: f64 = 0.12;
const MAX_CUT: f64 = 10.0;

/// Jak utwory wymieniają się głośnością w trakcie przejścia.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Shape {
    /// Dolicza to, co utwór sam wycisza na końcu albo rozkręca na początku.
    #[default]
    Adaptive,
    Even,
    Overlap,
    Gap,
    /// Po kliknięciu: nowy słychać od razu, stary dopiero gaśnie.
    Skip,
}

impl Shape {
    pub fn named(s: &str) -> Self {
        match s {
            "even" => Shape::Even,
            "overlap" => Shape::Overlap,
            "gap" => Shape::Gap,
            _ => Shape::Adaptive,
        }
    }
}

#[derive(Clone, Default)]
pub struct Blend {
    pub shape: Shape,
    pub out: Option<Env>,
    pub into: Option<Env>,
}

/// Moc fragmentu co 0,1 s względem jego głośnych miejsc.
#[derive(Clone, Debug)]
pub struct Env {
    from: f64,
    power: Vec<f64>,
    smooth: Vec<f64>,
}

fn average(v: &[f64], secs: f64) -> Vec<f64> {
    let half = ((secs / STEP / 2.0).round() as usize).max(1);
    let mut sum = vec![0.0; v.len() + 1];
    for (i, x) in v.iter().enumerate() {
        sum[i + 1] = sum[i] + x;
    }
    (0..v.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half).min(v.len()));
            (sum[b] - sum[a]) / (b - a) as f64
        })
        .collect()
}

impl Env {
    /// `blocks` to (sekunda, dB) co 0,1 s; cisza z początku pliku nie liczy się, bo przejście ją pomija.
    pub fn new(blocks: &[(f64, f64)]) -> Option<Self> {
        let first = blocks.iter().position(|b| b.1 > -60.0)?;
        let mut power: Vec<f64> = blocks[first..]
            .iter()
            .map(|b| 10f64.powf(b.1 / 10.0))
            .collect();
        let mut loud = average(&power, 1.0);
        loud.sort_by(f64::total_cmp);
        let top = loud[(loud.len() - 1) * 9 / 10].max(1e-9);
        power.iter_mut().for_each(|p| *p /= top);
        let smooth = average(&power, 1.5)
            .into_iter()
            .map(|p| p.clamp(1e-4, 1.0))
            .collect();
        Some(Env {
            from: blocks[first].0,
            power,
            smooth,
        })
    }

    /// Ile głosu utwór ma sam z siebie w sekundzie `t`; poza zmierzonym fragmentem pełny.
    pub fn at(&self, t: f64) -> f64 {
        let i = (t - self.from) / STEP;
        match i >= 0.0 {
            true => self.smooth.get(i as usize).copied().unwrap_or(1.0),
            false => 1.0,
        }
    }
}

/// Moc obu utworów w chwili `t` od 0 do 1, gdy same mają teraz `x` i `y`; `was` pilnuje, żeby żaden nie zawracał.
pub fn gains(shape: Shape, t: f64, x: f64, y: f64, was: (f64, f64)) -> (f64, f64) {
    let down = |t: f64| (t.clamp(0.0, 1.0) * FRAC_PI_2).cos().powi(2);
    match shape {
        Shape::Even => (down(t), 1.0 - down(t)),
        Shape::Overlap => (down(2.0 * t - 1.0), 1.0 - down(2.0 * t)),
        Shape::Gap => (down(t / 0.55), 1.0 - down((t - 0.45) / 0.55)),
        Shape::Skip => (down(t), 1.0 - down(3.0 * t)),
        Shape::Adaptive => {
            let into = ((1.0 - down(t)) / y).min(1.0).max(was.1);
            // stary trzyma poziom, póki nowy jest cichy, ale ostatnie 40% przejścia zawsze go zamyka
            let close = down((t - 0.6) / 0.4);
            let out = down(t).max((1.0 - into * y) * close) / x;
            (out.min(close).min(was.0), into)
        }
    }
}

/// Sekunda, w której przejście ma się skończyć: najmniej ciszy przy najmniejszej stracie końcówki.
/// `last` to koniec słyszalnego dźwięku, a `secs` długość przejścia w sekundach utworu.
pub fn end(out: &Env, into: Option<&Env>, last: f64, d: f64, secs: f64) -> f64 {
    let first = (d - 20.0)
        .max(last - MAX_CUT)
        .max(secs + 1.0)
        .max(out.from + secs);
    let level: Vec<f64> = average(&out.power, 0.8)
        .iter()
        .map(|p| (10.0 * p.max(1e-12).log10()).min(3.0))
        .collect();
    let index = |t: f64| (((t - out.from) / STEP).round().max(0.0) as usize).min(level.len());
    let gap = |db: f64| (QUIET_DB - db).clamp(0.0, 25.0);
    let sum = |a: f64, b: f64, f: &dyn Fn(f64) -> f64| -> f64 {
        let (a, b) = (index(a), index(b));
        level[a..b.max(a)].iter().map(|db| f(*db)).sum::<f64>() * STEP
    };
    let head = into.map_or(0.0, |e| e.from);
    let steps = (secs / STEP / 2.0).ceil().max(1.0) as usize;
    let cost = |e: f64| {
        let start = e - secs;
        let mut quiet = sum(first - secs, start, &gap);
        let mut was = (1.0, 0.0);
        for i in 0..steps {
            let t = (i as f64 + 0.5) / steps as f64;
            let x = out.at(start + t * secs);
            let y = into.map_or(1.0, |e| e.at(head + t * secs));
            was = gains(Shape::Adaptive, t, x, y, was);
            quiet += gap(10.0 * (was.0 * x + was.1 * y).max(1e-12).log10()) * secs / steps as f64;
        }
        quiet + LOST * sum(e, last, &|db| (db + 20.0).max(0.0))
    };
    let mut best = (cost(last), last);
    let mut e = last - 0.5;
    while e > first {
        let c = cost(e);
        // wcześniejsze zejście musi być słyszalnie lepsze
        if c < best.0 - 0.3 {
            best = (c, e);
        }
        e -= 0.5;
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(from: f64, db: impl Fn(f64) -> f64, secs: f64) -> Env {
        let blocks: Vec<_> = (0..(secs / STEP) as usize)
            .map(|i| (from + i as f64 * STEP, db(i as f64 * STEP)))
            .collect();
        Env::new(&blocks).unwrap()
    }

    /// Najcichsze miejsce przejścia w dB względem głośnych miejsc obu utworów.
    fn dip(shape: Shape, out: &Env, into: &Env, end: f64, secs: f64) -> f64 {
        let mut was = (1.0, 0.0);
        (0..60).fold(0.0, |low: f64, i| {
            let t = (i as f64 + 0.5) / 60.0;
            let (x, y) = (out.at(end - secs + t * secs), into.at(into.from + t * secs));
            was = gains(shape, t, x, y, was);
            low.min(10.0 * (was.0 * x + was.1 * y).log10())
        })
    }

    #[test]
    fn two_loud_songs_cross_at_equal_power() {
        let mut was = (1.0, 0.0);
        for i in 0..=20 {
            was = gains(Shape::Adaptive, i as f64 / 20.0, 1.0, 1.0, was);
            assert!((was.0 + was.1 - 1.0).abs() < 1e-9, "{was:?}");
        }
        assert!(was.0 < 1e-9);
    }

    #[test]
    fn every_shape_starts_with_the_old_song_and_ends_with_the_new_one() {
        use Shape::*;
        for s in [Adaptive, Even, Overlap, Gap, Skip] {
            assert_eq!(gains(s, 0.0, 1.0, 1.0, (1.0, 0.0)), (1.0, 0.0), "{s:?}");
            let (a, b) = gains(s, 1.0, 0.01, 0.01, (0.4, 0.4));
            assert!(a < 1e-9 && (b - 1.0).abs() < 1e-9, "{s:?} {a} {b}");
        }
    }

    #[test]
    fn a_song_that_fades_by_itself_hands_over_before_it_is_gone() {
        // 40 s: pełny głos, a od 25. sekundy gaśnie po 2,5 dB na sekundę
        let out = env(160.0, |t| -14.0 - (t - 25.0).max(0.0) * 2.5, 40.0);
        let into = env(0.0, |_| -14.0, 30.0);
        let last = 197.0;
        let e = end(&out, Some(&into), last, 200.0, 6.0);
        assert!((187.0..195.0).contains(&e), "{e}");
        let (old, new) = (
            dip(Shape::Even, &out, &into, last, 6.0),
            dip(Shape::Adaptive, &out, &into, e, 6.0),
        );
        assert!(old < -12.0 && new > QUIET_DB, "{old} {new}");
    }

    #[test]
    fn a_quiet_intro_keeps_the_old_song_up_and_a_steady_ending_is_not_cut() {
        let out = env(160.0, |_| -14.0, 40.0);
        let into = env(0.0, |t| if t < 5.0 { -40.0 } else { -14.0 }, 30.0);
        assert_eq!(end(&out, Some(&into), 200.0, 200.0, 6.0), 200.0);
        let at = |s| gains(s, 0.55, 1.0, into.at(3.3), (1.0, 0.5)).0;
        assert!(at(Shape::Adaptive) > 0.95 && at(Shape::Even) < 0.45);
        // cichszy, ale równy finał zostaje w całości
        let calm = env(160.0, |t| if t < 20.0 { -14.0 } else { -21.0 }, 40.0);
        assert_eq!(end(&calm, None, 200.0, 200.0, 6.0), 200.0);
    }

    #[test]
    fn silence_has_no_profile() {
        assert!(Env::new(&[(0.0, -80.0), (0.1, -90.0)]).is_none());
        assert!(Env::new(&[]).is_none());
    }
}
