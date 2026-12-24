// Krzywe ruchu jako odcinki wielomianów trzeciego stopnia od czasu, bo tylko takie liczy DirectComposition.
use std::time::Instant;

/// Krzywa przejścia; `Css` to cubic-bezier(x1, y1, x2, y2) z arkuszy stylów, a `Spring` to sprężyna o tłumieniu
/// krytycznym z prędkością startową w drogach na czas trwania.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ease {
    Linear,
    Css(f64, f64, f64, f64),
    Spring(f64),
}

/// Sztywność sprężyny na czas trwania: na końcu brakuje jej 0,05% drogi, a 90% robi w 0,4 czasu.
const STIFF: f64 = 10.0;

/// Czas `Step` dla ruchu takiego jak `spring(0)` Slinta o czasie `secs` (tam to okres drgań, ω = 2π/secs).
pub fn spring_secs(secs: f64) -> f64 {
    STIFF * secs / std::f64::consts::TAU
}

/// Odcinek ruchu: od `at` sekund przez `secs` z `from` do `to`.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub at: f64,
    pub secs: f64,
    pub from: f32,
    pub to: f32,
    pub ease: Ease,
}

impl Step {
    pub fn value(&self, t: f64) -> f32 {
        let x = if self.secs > 0.0 { ((t - self.at) / self.secs).clamp(0.0, 1.0) } else { 1.0 };
        if x >= 1.0 {
            return self.to;
        }
        self.from + (self.to - self.from) * self.ease.at(x) as f32
    }
}

/// Wartość w ruchu; przerwana w locie rusza dalej z tego samego miejsca i z tą samą prędkością.
#[derive(Clone, Copy, Debug)]
pub struct Anim {
    step: Step,
    start: Instant,
}

impl Anim {
    pub fn still(v: f32) -> Self {
        let step = Step { at: 0.0, secs: 0.0, from: v, to: v, ease: Ease::Linear };
        Anim { step, start: Instant::now() }
    }

    pub fn to(&self) -> f32 {
        self.step.to
    }

    pub fn now(&self) -> f32 {
        self.step.value(self.start.elapsed().as_secs_f64())
    }

    /// Zgasła i już się nie rusza, więc niczego na ekranie nie zmienia.
    pub fn out(&self) -> bool {
        self.step.to == 0.0 && self.start.elapsed().as_secs_f64() > self.step.at + self.step.secs
    }

    /// Sprężyną do `to` po `wait` s; None, gdy już tam jest albo jedzie.
    pub fn go(&mut self, to: f32, wait: f64, secs: f64) -> Option<Step> {
        (to != self.step.to).then(|| self.go_from(self.now(), to, wait, secs))
    }

    /// Jak `go`, ale z podanego miejsca, gdy zmienił się układ, w którym liczy się wartość.
    pub fn go_from(&mut self, from: f32, to: f32, wait: f64, secs: f64) -> Step {
        let t = self.start.elapsed().as_secs_f64();
        let speed = f64::from(self.step.value(t + 1e-3) - self.step.value(t - 1e-3)) / 2e-3;
        let way = f64::from(to - from);
        let v = if way.abs() > 1e-6 { speed * secs / way } else { 0.0 };
        // czekanie zatrzymałoby w miejscu coś, co właśnie jedzie
        let at = if v == 0.0 { wait } else { 0.0 };
        self.step = Step { at, secs, from, to, ease: Ease::Spring(v) };
        self.start = Instant::now();
        self.step
    }
}

/// Wielomian v(s) = a + b·s + c·s² + d·s³ od `at`, s = t − at; tak przyjmuje go IDCompositionAnimation::AddCubic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cubic {
    pub at: f64,
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
}

impl Cubic {
    pub fn value(&self, t: f64) -> f32 {
        let s = (t - self.at) as f32;
        self.a + s * (self.b + s * (self.c + s * self.d))
    }
}

/// Wartość krzywej CSS w chwili x ∈ [0, 1]; x(u) rośnie monotonicznie, więc bisekcja zawsze trafia.
pub fn css_bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    let curve = |p1: f64, p2: f64, u: f64| {
        let v = 1.0 - u;
        3.0 * p1 * u * v * v + 3.0 * p2 * u * u * v + u * u * u
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if curve(x1, x2, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    curve(y1, y2, (lo + hi) / 2.0)
}

impl Ease {
    fn at(self, x: f64) -> f64 {
        match self {
            Ease::Linear => x,
            Ease::Css(x1, y1, x2, y2) => css_bezier(x1, y1, x2, y2, x),
            Ease::Spring(v) => 1.0 - (1.0 + (STIFF - v) * x) * (-STIFF * x).exp(),
        }
    }
}

// 24 odcinki Hermite'a odtwarzają sprężynę i krzywe CSS z błędem pod pikselem przy przesunięciu o 1000 px
const PIECES: usize = 24;

/// Odcinki do AddCubic; po ostatnim kroku wartość stoi na `to`.
pub fn cubics(steps: &[Step]) -> Vec<Cubic> {
    let mut out = Vec::new();
    // bez odcinka od zera kompozytor nie wie, co pokazać podczas czekania na start
    if let Some(s) = steps.first().filter(|s| s.at > 0.0) {
        out.push(Cubic { at: 0.0, a: s.from, b: 0.0, c: 0.0, d: 0.0 });
    }
    for s in steps {
        let d = f64::from(s.to - s.from);
        if s.ease == Ease::Linear || s.secs <= 0.0 {
            let slope = if s.secs > 0.0 { d / s.secs } else { 0.0 };
            out.push(Cubic {
                at: s.at,
                a: s.from,
                b: slope as f32,
                c: 0.0,
                d: 0.0,
            });
        } else {
            let h = 1.0 / PIECES as f64;
            let v = |x: f64| f64::from(s.from) + d * s.ease.at(x.clamp(0.0, 1.0));
            // pochodna po czasie z różnic środkowych, na końcach jednostronna
            let dv = |x: f64| {
                let e = 1e-4;
                (v((x + e).min(1.0)) - v((x - e).max(0.0)))
                    / ((x + e).min(1.0) - (x - e).max(0.0))
                    / s.secs
            };
            for k in 0..PIECES {
                let (x0, x1) = (k as f64 * h, (k + 1) as f64 * h);
                let dt = h * s.secs;
                let (v0, v1, d0, d1) = (v(x0), v(x1), dv(x0), dv(x1));
                let c = (3.0 * (v1 - v0) / dt - 2.0 * d0 - d1) / dt;
                let dd = (2.0 * (v0 - v1) / dt + d0 + d1) / (dt * dt);
                out.push(Cubic {
                    at: s.at + x0 * s.secs,
                    a: v0 as f32,
                    b: d0 as f32,
                    c: c as f32,
                    d: dd as f32,
                });
            }
        }
        out.push(Cubic {
            at: s.at + s.secs,
            a: s.to,
            b: 0.0,
            c: 0.0,
            d: 0.0,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_bezier_hits_known_points() {
        assert!((css_bezier(0.0, 0.0, 1.0, 1.0, 0.3) - 0.3).abs() < 1e-9);
        // --slide-ease: po 20% czasu przebyte już ponad 60% drogi, na końcu dokładnie 1
        assert!(css_bezier(0.22, 1.0, 0.36, 1.0, 0.2) > 0.6);
        assert!((css_bezier(0.22, 1.0, 0.36, 1.0, 1.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn cubics_follow_the_css_curve() {
        let step = Step {
            at: 2.0,
            secs: 0.52,
            from: 0.0,
            to: -300.0,
            ease: Ease::Css(0.22, 1.0, 0.36, 1.0),
        };
        for ease in [step.ease, Ease::Spring(0.0), Ease::Spring(-6.0)] {
            let step = Step { ease, ..step };
            let parts = cubics(&[step]);
            let value = |t: f64| parts.iter().rev().find(|p| p.at <= t).unwrap().value(t);
            for i in 0..=100 {
                let t = 2.0 + f64::from(i) / 100.0 * 0.52;
                let (got, want) = (value(t), step.value(t));
                assert!((got - want).abs() < 0.3, "{ease:?} t={t} want {want} got {got}");
            }
            assert_eq!((value(0.0), value(1.9), value(5.0)), (0.0, 0.0, -300.0));
        }
    }

    #[test]
    fn an_interrupted_spring_keeps_its_place_and_speed() {
        let mut a = Anim::still(0.0);
        assert_eq!(a.go(0.0, 0.0, 0.8).map(|s| s.to), None);
        assert_eq!(a.go(100.0, 0.05, 0.8).map(|s| s.at), Some(0.05), "stojąca wartość może poczekać");
        // w połowie drogi, cofnięte zegarem zamiast czekania
        a.start -= std::time::Duration::from_millis(200);
        let t = a.start.elapsed().as_secs_f64();
        let (was, speed) = (a.step.value(t), (a.step.value(t + 1e-3) - a.step.value(t - 1e-3)) / 2e-3);
        let s = a.go(-50.0, 0.05, 0.8).unwrap();
        assert_eq!(s.at, 0.0);
        assert!((s.from - was).abs() < 2.0 && speed > 50.0);
        let after = (s.value(1e-3) - s.value(0.0)) / 1e-3;
        assert!((after - speed).abs() < speed * 0.1, "przed {speed}, po {after}");
        assert_eq!(s.value(0.8), -50.0);
    }

    #[test]
    fn a_faded_layer_is_out_only_after_its_motion() {
        let mut a = Anim::still(1.0);
        a.go(0.0, 0.0, 0.8);
        assert!(!a.out(), "jeszcze gaśnie");
        a.start -= std::time::Duration::from_secs(1);
        assert!(a.out());
        a.go(1.0, 0.0, 0.8);
        a.start -= std::time::Duration::from_secs(1);
        assert!(!a.out(), "świeci");
    }
}
