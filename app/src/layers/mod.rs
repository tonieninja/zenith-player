pub mod motion;

/// Lewa krawędź [x, x + width) w px okna po odbiciu dla pisma od prawej; Slint odbija tylko to, co rysuje sam.
pub fn flip_x(w: &slint::Window, x: f32, width: f32) -> f32 {
    match i_slint_core::mirrored() {
        true => w.size().width as f32 - x - width,
        false => x,
    }
}

/// `flip_x` dla prostokąta [x0, y0, x1, y1] w px okna.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn flip_rect(w: &slint::Window, [x0, y0, x1, y1]: [usize; 4]) -> [usize; 4] {
    let left = flip_x(w, x0 as f32, (x1 - x0) as f32).max(0.0) as usize;
    [left, y0, left + x1 - x0, y1]
}
#[cfg(windows)]
pub mod windows;
