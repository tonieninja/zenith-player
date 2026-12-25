// Rozmycie Gaussa jak `text-shadow` w CSS (σ = promień / 2), liczone trzema przejściami średniej ruchomej.

/// Szerokości trzech pudełek, które razem dają Gaussa o odchyleniu `sigma` (W. Jarosz, „Fast image convolutions”).
fn boxes(sigma: f32) -> [usize; 3] {
    let n = 3.0;
    let ideal = (12.0 * sigma * sigma / n + 1.0).sqrt();
    let mut lo = ideal.floor() as i32;
    if lo % 2 == 0 {
        lo -= 1;
    }
    let lo = lo.max(1);
    let up = lo + 2;
    let (l, s) = (lo as f32, sigma);
    let m = ((12.0 * s * s - n * l * l - 4.0 * n * l - 3.0 * n) / (-4.0 * l - 4.0)).round() as i32;
    std::array::from_fn(|i| {
        if (i as i32) < m {
            lo as usize
        } else {
            up as usize
        }
    })
}

/// Średnia ruchoma po wierszach; poza krawędzią zero, bo tło kafelka jest przezroczyste.
fn box_rows(src: &[f32], dst: &mut [f32], w: usize, h: usize, size: usize) {
    let r = size / 2;
    let inv = 1.0 / size as f32;
    for y in 0..h {
        let row = &src[y * w..(y + 1) * w];
        let out = &mut dst[y * w..(y + 1) * w];
        let mut acc: f32 = row.iter().take(r + 1).sum();
        for x in 0..w {
            out[x] = acc * inv;
            if x + r + 1 < w {
                acc += row[x + r + 1];
            }
            if x >= r {
                acc -= row[x - r];
            }
        }
    }
}

fn transpose(src: &[f32], out: &mut [f32], w: usize, h: usize) {
    for y in 0..h {
        for x in 0..w {
            out[x * h + y] = src[y * w + x];
        }
    }
}

/// Rozmyty jeden wiersz; cień prostokąta bez zaokrągleń to iloczyn dwóch takich profili.
pub fn gauss_row(src: &[f32], sigma: f32) -> Vec<f32> {
    let mut a = src.to_vec();
    if sigma < 0.5 {
        return a;
    }
    let mut b = vec![0.0; a.len()];
    for s in boxes(sigma) {
        box_rows(&a, &mut b, a.len(), 1, s);
        std::mem::swap(&mut a, &mut b);
    }
    a
}

/// Rozmyta kopia jednokanałowego obrazu w×h.
pub fn gauss(src: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    if sigma < 0.5 {
        return src.to_vec();
    }
    // dwa bufory na całość: z pięcioma jeden szeroki wiersz tekstu brał na chwilę 6 MB
    let mut a = src.to_vec();
    let mut b = vec![0.0; w * h];
    for (w, h) in [(w, h), (h, w)] {
        // pudełko szerokości 1 niczego nie rozmywa, a przy małej σ takie są dwa z trzech
        for s in boxes(sigma).into_iter().filter(|s| *s > 1) {
            box_rows(&a, &mut b, w, h, s);
            std::mem::swap(&mut a, &mut b);
        }
        transpose(&a, &mut b, w, h);
        std::mem::swap(&mut a, &mut b);
    }
    a
}

/// Kanał alfa pomniejszony `f` razy (średnia z bloków f×f) i otoczony marginesem `pad` w nowej skali.
pub fn shrink_alpha(
    alpha: &[u8],
    w: usize,
    h: usize,
    f: usize,
    pad: usize,
) -> (Vec<f32>, usize, usize) {
    let (sw, sh) = (w.div_ceil(f) + 2 * pad, h.div_ceil(f) + 2 * pad);
    let mut out = vec![0.0; sw * sh];
    let norm = 1.0 / (255.0 * (f * f) as f32);
    for (y, row) in alpha.chunks_exact(w.max(1)).take(h).enumerate() {
        let to = &mut out[(y / f + pad) * sw + pad..];
        for (o, block) in to.iter_mut().zip(row.chunks(f)) {
            block.iter().for_each(|a| *o += f32::from(*a) * norm);
        }
    }
    (out, sw, sh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_keeps_energy_and_spreads_like_gauss() {
        let (w, h) = (101, 101);
        let mut img = vec![0.0; w * h];
        img[50 * w + 50] = 1.0;
        let out = gauss(&img, w, h, 6.0);
        let sum: f32 = out.iter().sum();
        assert!((sum - 1.0).abs() < 1e-3, "suma {sum}");
        // odchylenie standardowe w osi x bliskie σ
        let var: f32 = (0..w)
            .map(|x| {
                let col: f32 = (0..h).map(|y| out[y * w + x]).sum();
                col * ((x as f32 - 50.0).powi(2))
            })
            .sum();
        assert!((var.sqrt() - 6.0).abs() < 0.4, "σ {}", var.sqrt());
    }

    #[test]
    fn shrink_averages_blocks() {
        let alpha = [255u8, 255, 0, 0, 255, 255, 0, 0];
        let (out, w, h) = shrink_alpha(&alpha, 4, 2, 2, 1);
        assert_eq!((w, h), (4, 3));
        assert!((out[w + 1] - 1.0).abs() < 1e-6);
        assert_eq!(out[w + 2], 0.0);
    }
}
