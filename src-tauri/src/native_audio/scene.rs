//! Sceny dźwięku: 8D, impreza zza ściany, stare radio i mocny bas.
use super::dsp::{fade_step, headroom, high_pass, low_pass, low_shelf, toward, Coefs, BASS_HZ};
use std::f32::consts::{FRAC_PI_4, SQRT_2, TAU};

pub const OFF: u8 = 0;
pub const ORBIT: u8 = 1;
pub const WALL: u8 = 2;
pub const RADIO: u8 = 3;
pub const BASS: u8 = 4;

// jedno okrążenie głowy; szybsze męczy, wolniejszego nie słychać jako ruchu
const TURN_SECS: f32 = 9.0;
const DEPTH: f32 = 0.8;
// o tyle później dźwięk z boku dochodzi do dalszego ucha
const FAR_SECS: f32 = 0.000_65;
const BASS_DB: f64 = 8.0;

pub struct Scene {
    sr: f32,
    kind: u8,
    mix: f32,
    step: f32,
    angle: f32,
    line: Vec<[f32; 2]>,
    at: usize,
    ear: [f32; 2],
    coefs: [Coefs; 2],
    z: [[[f64; 4]; 2]; 2],
    // ile zostaje ze stereo i głośność po filtrach
    side: f32,
    gain: f64,
}

impl Scene {
    pub fn new(sr: u32) -> Self {
        let sr = sr as f32;
        let flat = low_shelf(BASS_HZ, 0.707, 0.0, f64::from(sr));
        Scene {
            sr,
            kind: OFF,
            mix: 0.0,
            step: fade_step(f64::from(sr)),
            angle: 0.0,
            line: vec![[0.0; 2]; (FAR_SECS * sr) as usize + 2],
            at: 0,
            ear: [0.0; 2],
            coefs: [flat; 2],
            z: [[[0.0; 4]; 2]; 2],
            side: 1.0,
            gain: 1.0,
        }
    }

    pub fn idle(&self) -> bool {
        self.mix == 0.0
    }

    fn start(&mut self, kind: u8) {
        self.kind = kind;
        self.angle = 0.0;
        self.line.fill([0.0; 2]);
        self.ear = [0.0; 2];
        self.z = [[[0.0; 4]; 2]; 2];
        let sr = f64::from(self.sr);
        (self.coefs, self.side, self.gain) = match kind {
            WALL => ([low_pass(420.0, 0.9, sr); 2], 0.3, 1.5),
            RADIO => (
                [high_pass(420.0, 0.8, sr), low_pass(3200.0, 1.1, sr)],
                0.0,
                1.3,
            ),
            _ => (
                [
                    low_shelf(BASS_HZ, 0.707, BASS_DB, sr),
                    low_shelf(BASS_HZ, 0.707, 0.0, sr),
                ],
                1.0,
                headroom(&[BASS_DB]),
            ),
        };
    }

    pub fn process(&mut self, stereo: &mut [f32], want: u8) {
        if self.idle() {
            if want == OFF {
                return;
            }
            self.start(want);
        }
        // inna scena najpierw wycisza poprzednią, więc zmiana nie trzaska
        let to = if want == self.kind { 1.0 } else { 0.0 };
        for fr in stereo.as_chunks_mut::<2>().0 {
            self.mix = toward(self.mix, to, self.step);
            let wet = if self.kind == ORBIT {
                self.orbit(*fr)
            } else {
                self.filter(*fr)
            };
            for (v, w) in fr.iter_mut().zip(wet) {
                *v += (w - *v) * self.mix;
            }
        }
    }

    fn orbit(&mut self, fr: [f32; 2]) -> [f32; 2] {
        self.angle = (self.angle + TAU / (TURN_SECS * self.sr)) % TAU;
        let (sin, cos) = self.angle.sin_cos();
        let (mid, side) = ((fr[0] + fr[1]) * 0.5, (fr[0] - fr[1]) * 0.35);
        let len = self.line.len();
        self.at = (self.at + 1) % len;
        self.line[self.at] = [mid + side, mid - side];
        let behind = (1.0 - cos) * 0.5;
        std::array::from_fn(|ch| {
            // 1 to źródło po stronie tego ucha, −1 po przeciwnej
            let near = if ch == 0 { -sin } else { sin } * DEPTH;
            let far = (-near).max(0.0);
            let late = far * FAR_SECS * self.sr;
            let (n, part) = (late as usize, late.fract());
            let back = |n: usize| self.line[(self.at + len - n.min(len - 1)) % len][ch];
            let x = back(n) + (back(n + 1) - back(n)) * part;
            // głowa zasłania dalsze ucho, a źródło z tyłu brzmi ciemniej
            let open = 1.0 - 0.75 * far - 0.25 * behind;
            self.ear[ch] += (x - self.ear[ch]) * open;
            self.ear[ch] * (FRAC_PI_4 * (1.0 + near)).sin() * SQRT_2 * 0.85
        })
    }

    fn filter(&mut self, fr: [f32; 2]) -> [f32; 2] {
        let (mid, side) = ((fr[0] + fr[1]) * 0.5, (fr[0] - fr[1]) * 0.5 * self.side);
        let input = [mid + side, mid - side];
        std::array::from_fn(|ch| {
            let x = f64::from(input[ch]) * self.gain;
            let y = self.coefs[0].run(&mut self.z[0][ch], x);
            self.coefs[1].run(&mut self.z[1][ch], y) as f32
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 48000;

    fn tone(hz: f32, secs: f32) -> Vec<f32> {
        let n = (secs * SR as f32) as usize;
        (0..n)
            .flat_map(|i| [(TAU * hz * i as f32 / SR as f32).sin() * 0.3; 2])
            .collect()
    }

    fn level(v: &[f32], ch: usize) -> f32 {
        let one: Vec<f32> = v.iter().skip(ch).step_by(2).copied().collect();
        (one.iter().map(|x| x * x).sum::<f32>() / one.len() as f32).sqrt()
    }

    #[test]
    fn eight_d_goes_round_the_head() {
        let mut s = Scene::new(SR);
        let mut v = tone(1000.0, TURN_SECS);
        s.process(&mut v, ORBIT);
        let at = |part: f32| {
            let i = (part * TURN_SECS * SR as f32) as usize * 2;
            &v[i..i + 4800]
        };
        assert!(
            level(at(0.25), 1) > level(at(0.25), 0) * 3.0,
            "prawe ucho po ćwierci okrążenia"
        );
        assert!(
            level(at(0.74), 0) > level(at(0.74), 1) * 3.0,
            "lewe po trzech ćwierciach"
        );
        let front = level(at(0.01), 0) / level(at(0.01), 1);
        assert!((0.8..1.25).contains(&front), "{front}");
        assert!(v.iter().all(|x| x.abs() < 0.5));
    }

    #[test]
    fn the_wall_keeps_bass_and_the_radio_keeps_the_voice() {
        let heard = |kind: u8, hz: f32| {
            let (mut s, mut v) = (Scene::new(SR), tone(hz, 0.5));
            let dry = level(&v[24000..], 0);
            s.process(&mut v, kind);
            level(&v[24000..], 0) / dry
        };
        assert!(heard(WALL, 80.0) > 1.0 && heard(WALL, 5000.0) < 0.02);
        assert!(
            heard(RADIO, 80.0) < 0.1 && heard(RADIO, 1200.0) > 0.9 && heard(RADIO, 12000.0) < 0.15
        );
        assert!(heard(BASS, 40.0) > 1.8 && heard(BASS, 5000.0) < 1.01);
    }

    #[test]
    fn switched_off_it_changes_no_sample_and_never_clicks() {
        let mut s = Scene::new(SR);
        let jump = |v: &[f32]| {
            v.windows(3)
                .map(|w| (w[2] - w[0]).abs())
                .fold(0.0, f32::max)
        };
        let clean = jump(&tone(200.0, 0.1));
        let mut all = Vec::new();
        let src = tone(200.0, 0.6);
        for (i, part) in src.chunks(9600).enumerate() {
            let mut v = part.to_vec();
            s.process(&mut v, [ORBIT, WALL, WALL, BASS, OFF, OFF][i]);
            all.extend(v);
        }
        assert!(jump(&all) < clean * 4.0, "{} wobec {clean}", jump(&all));
        assert!(s.idle());
        assert_eq!(all[all.len() - 100..], src[src.len() - 100..]);
    }
}
