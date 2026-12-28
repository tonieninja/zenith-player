//! Fala utworu na pasku postępu: słupki z pliku, który i tak gra, więc nic nie pobiera się drugi raz.
use crate::ui::{AppWindow, Now};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use zenith_player_lib::native_audio::{self as na, Snapshot};
use zenith_player_lib::rt;

#[derive(Default)]
struct St {
    src: String,
    levels: Vec<u8>,
    // rozmiar maski w pikselach, dla którego jest narysowana
    drawn: (u32, u32),
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
}

/// Biała maska ze słupkami 0,7 szerokości albo z gładką falą; kolor nadaje Slint, osobno zagranej części i reszcie.
fn mask(levels: &[u8], pw: u32, ph: u32, smooth: bool) -> SharedPixelBuffer<Rgba8Pixel> {
    let level = |i: usize| levels.get(i.min(levels.len().saturating_sub(1))).map_or(0.0, |v| f32::from(*v) / 255.0);
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(pw, ph);
    let (step, mid) = (pw as f32 / levels.len().max(1) as f32, ph as f32 / 2.0);
    for (i, px) in buf.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = ((i as u32 % pw) as f32, (i as u32 / pw) as f32);
        let bar = ((x + 0.5) / step) as usize;
        let from = bar as f32 * step;
        // krycie z części piksela pod słupkiem, bo przy wąskim oknie słupek ma mniej niż dwa piksele
        let (wide, tall) = if smooth {
            let at = ((x + 0.5) / step - 0.5).max(0.0);
            let (i, t) = (at as usize, at.fract());
            // łuk kosinusa zamiast prostej, bo przy szerokim oknie widać byłoby załamania
            let t = 0.5 - 0.5 * (t * std::f32::consts::PI).cos();
            (1.0, level(i) + (level(i + 1) - level(i)) * t)
        } else {
            (((x + 1.0).min(from + step * 0.7) - x.max(from)).clamp(0.0, 1.0), level(bar))
        };
        let half = (tall * 15.0).max(0.75) / 16.0 * mid;
        let tall = ((y + 1.0).min(mid + half) - y.max(mid - half)).clamp(0.0, 1.0);
        *px = Rgba8Pixel::new(255, 255, 255, (wide * tall * 255.0).round() as u8);
    }
    buf
}

/// Wołane z każdym odświeżeniem paska; dekodowanie idzie raz na utwór, na wątku obok.
pub fn sync(w: &AppWindow, snap: &Snapshot, d: f64) {
    let on = crate::sound::flag("zenith_wave_seekbar", false) && d >= 5.0;
    let src = if on { snap.src.as_str() } else { "" };
    let ask = ST.with(|st| {
        let mut st = st.borrow_mut();
        if st.src == src {
            return false;
        }
        *st = St { src: src.into(), ..Default::default() };
        let now = w.global::<Now>();
        if now.get_has_wave() {
            now.set_has_wave(false);
            now.set_wave(Image::default());
        }
        !src.is_empty()
    });
    if ask {
        let src = src.to_string();
        rt::spawn(async move {
            let levels = na::zaudio_waveform(src.clone(), d).await.unwrap_or_default();
            let _ = slint::invoke_from_event_loop(move || {
                ST.with(|st| {
                    let mut st = st.borrow_mut();
                    if st.src == src {
                        st.levels = levels;
                    }
                });
                crate::player::poke();
            });
        });
    }
    draw(w);
}

fn draw(w: &AppWindow) {
    let now = w.global::<Now>();
    let k = w.window().scale_factor();
    let size = ((now.get_track_w() * k).round() as u32, (22.0 * k).round() as u32);
    let new = ST.with(|st| {
        let mut st = st.borrow_mut();
        let due = !st.levels.is_empty() && size.0 > 0 && st.drawn != size;
        due.then(|| {
            st.drawn = size;
            mask(&st.levels, size.0, size.1, crate::plugin_opts::pick("wave-seek:style") == "smooth")
        })
    });
    if let Some(m) = new {
        now.set_wave(Image::from_rgba8(m));
        now.set_has_wave(true);
    }
}

/// Zmieniony styl rysuje maskę od nowa.
pub fn restyle() {
    ST.with(|st| st.borrow_mut().drawn = (0, 0));
    crate::player::poke();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_grow_from_the_middle_and_silence_still_shows() {
        let (pw, ph) = (20, 32);
        let m = mask(&[255, 0], pw, ph, false);
        let a = |x: u32, y: u32| m.as_slice()[(y * pw + x) as usize].a;
        assert_eq!((a(2, 2), a(2, 30), a(2, 0)), (255, 255, 0), "pełny poziom to 30 z 32 px");
        assert_eq!(a(8, 16), 0, "przerwa między słupkami");
        assert!(a(12, 15) > 0 && a(12, 12) == 0, "cisza to cienka kreska na środku");
        let m = mask(&[255, 0], pw, ph, true);
        let tall = |x: u32| (0..ph).filter(|y| m.as_slice()[(y * pw + x) as usize].a > 127).count();
        assert!(tall(4) > tall(9) && tall(9) > tall(14), "gładka fala opada bez przerw");
    }
}
