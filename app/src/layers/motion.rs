// Krzywe ruchu jako odcinki wielomianów trzeciego stopnia od czasu, bo tylko takie liczy DirectComposition.

/// Krzywa przejścia; `Css` to cubic-bezier(x1, y1, x2, y2) z arkuszy stylów.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ease {
    Linear,
    Css(f64, f64, f64, f64),
}

/// `--slide-ease` z SyncedLyricsRail.css.
pub const SLIDE: Ease = Ease::Css(0.22, 1.0, 0.36, 1.0);

/// Odcinek ruchu: od `at` sekund przez `secs` z `from` do `to`.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub at: f64,
    pub secs: f64,
    pub from: f32,
    pub to: f32,
    pub ease: Ease,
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
        }
    }
}

// 12 odcinków Hermite'a odtwarza SLIDE z błędem poniżej 0,2% drogi, czyli pod pikselem przy przesunięciu o 300 px
const PIECES: usize = 12;

/// Odcinki do AddCubic; po ostatnim kroku wartość stoi na `to`.
pub fn cubics(steps: &[Step]) -> Vec<Cubic> {
    let mut out = Vec::new();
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
        // ease-out z SLIDE: po 20% czasu przebyte już ponad 60% drogi, na końcu dokładnie 1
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
            ease: SLIDE,
        };
        let parts = cubics(&[step]);
        let value = |t: f64| {
            let p = parts.iter().rev().find(|p| p.at <= t).unwrap();
            p.value(t)
        };
        for i in 0..=100 {
            let x = i as f64 / 100.0;
            let want = -300.0 * css_bezier(0.22, 1.0, 0.36, 1.0, x);
            let got = value(2.0 + x * 0.52);
            assert!(
                (f64::from(got) - want).abs() < 0.6,
                "x={x} want {want} got {got}"
            );
        }
        assert_eq!(value(5.0), -300.0);
    }
}
