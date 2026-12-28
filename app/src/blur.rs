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

/// To samo co `box_rows`, ale w dół; cały wiersz sum naraz liczy się kilka razy szybciej niż punkt po punkcie.
fn box_cols(src: &[f32], dst: &mut [f32], w: usize, h: usize, size: usize) {
    let r = size / 2;
    let inv = 1.0 / size as f32;
    let row = |y: usize| &src[y * w..(y + 1) * w];
    let none = vec![0.0; w];
    let mut acc = none.clone();
    for y in 0..h.min(r + 1) {
        acc.iter_mut().zip(row(y)).for_each(|(a, v)| *a += v);
    }
    for (y, out) in dst.chunks_exact_mut(w).enumerate() {
        let add = if y + r + 1 < h { row(y + r + 1) } else { &none[..] };
        let sub = if y >= r { row(y - r) } else { &none[..] };
        for (((o, a), add), sub) in out.iter_mut().zip(&mut acc).zip(add).zip(sub) {
            *o = *a * inv;
            *a = *a + add - sub;
        }
    }
}

/// Kwadratami, bo wiersz zapisywany prosto w kolumnę chybiał pamięć podręczną przy każdym punkcie.
fn transpose(src: &[f32], out: &mut [f32], w: usize, h: usize) {
    const N: usize = 16;
    for top in (0..h).step_by(N) {
        for left in (0..w).step_by(N) {
            for y in top..(top + N).min(h) {
                for x in left..(left + N).min(w) {
                    out[x * h + y] = src[y * w + x];
                }
            }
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
    if sigma < 0.5 || src.is_empty() {
        return src.to_vec();
    }
    // dwa bufory na całość: z pięcioma jeden szeroki wiersz tekstu brał na chwilę 6 MB
    let mut a = src.to_vec();
    let mut b = vec![0.0; w * h];
    for (w, h) in [(w, h), (h, w)] {
        transpose(&a, &mut b, w, h);
        std::mem::swap(&mut a, &mut b);
        // pudełko szerokości 1 niczego nie rozmywa, a przy małej σ takie są dwa z trzech
        for s in boxes(sigma).into_iter().filter(|s| *s > 1) {
            box_cols(&a, &mut b, h, w, s);
            std::mem::swap(&mut a, &mut b);
        }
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
    fn columns_at_once_give_the_same_pixels() {
        let (w, h) = (37, 21);
        let img: Vec<f32> = (0..w * h).map(|i| (i * 7919 % 256) as f32).collect();
        let mut turned = vec![0.0; w * h];
        transpose(&img, &mut turned, w, h);
        for size in [3, 5, 41] {
            let (mut one, mut all, mut back) = (vec![0.0; w * h], vec![0.0; w * h], vec![0.0; w * h]);
            box_rows(&turned, &mut one, h, w, size);
            box_cols(&img, &mut all, w, h, size);
            transpose(&one, &mut back, h, w);
            assert_eq!(all, back, "pudełko {size}");
        }
    }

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
