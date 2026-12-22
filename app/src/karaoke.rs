// Wymazywanie karaoke jak LyricKaraokeText.tsx: wspólna oś pikseli przez wiersze ekranu i klatki dla każdego z nich.
use crate::layers::motion::Cubic;

/// Wiersz ekranu: x i szerokość tekstu, pas pionowy na poświatę i miejsce na osi (piksele wierszy przed nim).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub x: f32,
    pub w: f32,
    pub y0: f32,
    pub y1: f32,
    pub at: f32,
}

/// Czasy wypełniania linii: początek, koniec (lyricLineEnd) i słowa (s od początku, znaki UTF-16 już zaśpiewane).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timing {
    pub start: f64,
    pub end: f64,
    pub words: Vec<(f64, usize)>,
}

/// Linia tekstu z czasami: (czas, tekst, słowa).
pub type Line = (f64, String, Vec<(f64, usize)>);

/// Odcinki animacji, chwila ich końca i wartość od tej chwili.
pub type Parts = (Vec<Cubic>, f64, f32);

/// Czasy wszystkich linii tekstu w kolejności piosenki.
pub fn timings(lines: &[Line]) -> Vec<Timing> {
    lines
        .iter()
        .enumerate()
        .map(|(i, (time, text, words))| Timing {
            start: *time,
            end: line_end(*time, lines.get(i + 1).map(|l| l.0), text),
            words: words.clone(),
        })
        .collect()
}

/// (sekunda od początku linii, piksel osi).
pub type Mark = (f64, f32);

/// measureRows: pasy dzielą odstęp między wierszami po połowie, skrajne wychodzą o `pad` poza tekst.
pub fn rows(lines: &[[f32; 4]], w: f32, h: f32, pad: f32) -> Vec<Row> {
    let fallback = [[0.0, w, 0.0, h]];
    let lines = if lines.is_empty() {
        &fallback[..]
    } else {
        lines
    };
    let mut at = 0.0;
    let mut out = Vec::with_capacity(lines.len());
    for (i, l) in lines.iter().enumerate() {
        let y0 = match i {
            0 => l[2].min(0.0) - pad,
            _ => (lines[i - 1][3] + l[2]) / 2.0,
        };
        let y1 = match lines.get(i + 1) {
            Some(n) => (l[3] + n[2]) / 2.0,
            None => l[3].max(h) + pad,
        };
        let row = Row {
            x: l[0].floor(),
            w: (l[1] - l[0]).ceil().max(1.0),
            y0: y0.floor(),
            y1: y1.ceil(),
            at,
        };
        at += row.w;
        out.push(row);
    }
    out
}

pub fn rows_end(rows: &[Row]) -> f32 {
    rows.last().map_or(0.0, |r| r.at + r.w)
}

/// pixels() z wordMarks: prawa krawędź znaku (wiersz i x kursora za nim) na osi wierszy.
pub fn axis_px(rows: &[Row], line: usize, x: f32) -> f32 {
    let Some(r) = rows.get(line).or(rows.last()) else {
        return 0.0;
    };
    r.at + (x - r.x).clamp(0.0, r.w)
}

/// Bajt za `n` jednostkami UTF-16, bo czasy słów liczą znaki jak długość napisu w JS; None za końcem.
pub fn utf16_byte(text: &str, n: usize) -> Option<usize> {
    let mut units = 0;
    for (b, c) in text.char_indices() {
        if units >= n {
            return Some(b);
        }
        units += c.len_utf16();
    }
    (units >= n).then_some(text.len())
}

/// Bajty do sondy dla czasów słów i dla każdego słowa numer jego kursora (None za końcem tekstu).
pub fn probe_offsets(text: &str, words: &[(f64, usize)]) -> (Vec<usize>, Vec<Option<usize>>) {
    let mut offsets = Vec::new();
    let refs = words
        .iter()
        .map(|&(_, chars)| {
            let b = utf16_byte(text, chars).filter(|&b| chars >= 1 && b < text.len())?;
            offsets.push(b);
            Some(offsets.len() - 1)
        })
        .collect();
    (offsets, refs)
}

/// lyricLineEnd: koniec wypełniania; bez znacznika przerwy linia przed solówką wypełniałaby się do następnej.
pub fn line_end(time: f64, next: Option<f64>, text: &str) -> f64 {
    let next = next.unwrap_or(time + 4.0);
    next.min(time + (text.chars().count() as f64 * 0.25).max(5.0))
}

/// Czas wypełniania linii: najmniej 0,32 s i nie krócej niż do ostatniego słowa.
pub fn span(start: f64, end: f64, words: &[(f64, usize)]) -> f64 {
    let last = words.last().map_or(0.0, |w| w.0);
    0.32f64.max(end - start).max(last)
}

/// RTL_FIRST: linia, której pierwsza litera jest z pisma od prawej, zostaje bez wypełnienia od lewej.
pub fn rtl_first(text: &str) -> bool {
    text.chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(|c| matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF))
}

/// rowFrames: klatki wiersza ekranu jako (część czasu linii 0–1, wypełniona część wiersza 0–1).
pub fn row_frames(marks: &[Mark], span: f64, at: f32, width: f32) -> Vec<(f64, f32)> {
    let width = width.max(1e-3);
    let mut out = Vec::new();
    let mut add = |t: f64, px: f32| {
        out.push((
            (t / span).clamp(0.0, 1.0),
            ((px - at) / width).clamp(0.0, 1.0),
        ))
    };
    let (mut t0, mut p0) = (0.0, 0.0);
    for &(t, p) in marks {
        // wejście w wiersz i wyjście z niego wypadają w środku słowa tylko wtedy, gdy to słowo się łamie
        for edge in [at, at + width] {
            if p0 < edge && edge < p {
                add(t0 + f64::from((edge - p0) / (p - p0)) * (t - t0), edge);
            }
        }
        add(t, p);
        (t0, p0) = (t, p);
    }
    out
}

/// Długość w sekundach i prędkość klatki `k`; None, gdy nic nie trwa.
fn stretch(frames: &[(f64, f32)], span: f64, k: usize) -> Option<(f64, f64)> {
    let ((o0, p0), (o1, p1)) = (*frames.get(k)?, *frames.get(k + 1)?);
    let h = (o1 - o0) * span;
    (h > 0.0).then(|| (h, f64::from(p1 - p0) / h))
}

/// Prędkość na granicy dwóch klatek (Fritsch-Carlson): wypełnienie nie szarpie między słowami, a w słowa trafia co do ms.
fn joint(own: (f64, f64), other: Option<(f64, f64)>, p: f32) -> f64 {
    match other {
        // wiersz ekranu zaczyna się i kończy w pędzie, bo krawędź biegnie dalej w sąsiednim
        None => own.1,
        Some((_, 0.0)) if p <= 0.0 || p >= 1.0 => own.1,
        Some((h, d)) if d * own.1 > 0.0 => {
            let (w0, w1) = (2.0 * h + own.0, h + 2.0 * own.0);
            (w0 + w1) / (w0 / own.1 + w1 / d)
        }
        _ => 0.0,
    }
}

/// Wypełnienie wiersza jako odcinki od początku linii, w sekundach piosenki.
fn pieces(frames: &[(f64, f32)], span: f64) -> Vec<Cubic> {
    (0..frames.len())
        .filter_map(|k| {
            let own @ (h, d) = stretch(frames, span, k)?;
            let ((o0, p0), p1) = (frames[k], frames[k + 1].1);
            let before = k.checked_sub(1).and_then(|k| stretch(frames, span, k));
            let (m0, m1) = (joint(own, before, p0), joint(own, stretch(frames, span, k + 1), p1));
            Some(Cubic {
                at: o0 * span,
                a: p0,
                b: m0 as f32,
                c: ((3.0 * d - 2.0 * m0 - m1) / h) as f32,
                d: ((m0 + m1 - 2.0 * d) / (h * h)) as f32,
            })
        })
        .collect()
}

/// Wypełniona część wiersza w chwili `t` (s od początku linii).
pub fn part_at(frames: &[(f64, f32)], span: f64, t: f64) -> f32 {
    let (first, last) = (frames.first().map_or(0.0, |f| f.1), frames.last().map_or(0.0, |f| f.1));
    if t >= span {
        return last;
    }
    pieces(frames, span).iter().rev().find(|c| c.at <= t).map_or(first, |c| c.value(t).clamp(0.0, 1.0))
}

/// Odcinki DirectComposition dla `value(część)` od teraz, gdy linia stoi w `pos` i gra z tempem `rate`:
/// (wartość teraz, odcinki z chwilą i wartością końca); bez odcinków, gdy stoi albo już się wypełniła.
pub fn curve(
    frames: &[(f64, f32)],
    span: f64,
    pos: f64,
    rate: f64,
    value: impl Fn(f32) -> f32,
) -> (f32, Option<Parts>) {
    let now = value(part_at(frames, span, pos.clamp(0.0, span)));
    if rate <= 0.0 || pos >= span || frames.is_empty() {
        return (now, None);
    }
    let real = |t: f64| (t - pos) / rate;
    let mut out = Vec::new();
    if pos < 0.0 {
        out.push(Cubic {
            at: 0.0,
            a: now,
            b: 0.0,
            c: 0.0,
            d: 0.0,
        });
    }
    // `value` jest liniowe, więc wielomian części daje wielomian pikseli
    let (zero, one) = (value(0.0), value(1.0) - value(0.0));
    let parts = pieces(frames, span);
    for (k, c) in parts.iter().enumerate() {
        if parts.get(k + 1).map_or(span, |n| n.at) <= pos {
            continue;
        }
        // ten sam wielomian liczony od chwili `s` i w czasie ekranu zamiast piosenki
        let s = c.at.max(pos);
        let (x, r) = ((s - c.at) as f32, rate as f32);
        out.push(Cubic {
            at: real(s),
            a: zero + one * c.value(s),
            b: one * (c.b + x * (2.0 * c.c + 3.0 * c.d * x)) * r,
            c: one * (c.c + 3.0 * c.d * x) * r * r,
            d: one * c.d * r * r * r,
        });
    }
    let end = value(frames.last().map_or(0.0, |f| f.1));
    Some(out)
        .filter(|o| !o.is_empty())
        .map_or((now, None), |o| (now, Some((o, real(span), end))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(parts: &[Cubic], end_at: f64, end: f32, t: f64) -> f32 {
        if t >= end_at {
            return end;
        }
        parts.iter().rev().find(|p| p.at <= t).unwrap().value(t)
    }

    #[test]
    fn two_rows_fill_one_after_another_like_the_web() {
        let rows = rows(
            &[[0.0, 300.0, 0.0, 36.0], [0.0, 100.0, 36.0, 72.0]],
            300.0,
            72.0,
            16.0,
        );
        assert_eq!(rows[0].y0, -16.0);
        assert_eq!(rows[0].y1, 36.0);
        assert_eq!(rows[1].at, 300.0);
        assert_eq!(rows[1].y1, 88.0);
        let marks = [(0.0, 0.0), (4.0, rows_end(&rows))];
        let first = row_frames(&marks, 4.0, rows[0].at, rows[0].w);
        let second = row_frames(&marks, 4.0, rows[1].at, rows[1].w);
        // 300 z 400 px osi: pierwszy wiersz kończy się po 3 s, drugi dopiero wtedy rusza
        assert!((part_at(&first, 4.0, 1.5) - 0.5).abs() < 1e-6);
        assert_eq!(part_at(&first, 4.0, 3.0), 1.0);
        assert_eq!(part_at(&second, 4.0, 2.9), 0.0);
        assert!((part_at(&second, 4.0, 3.5) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn curve_starts_from_the_playing_position() {
        let frames = row_frames(&[(0.0, 0.0), (2.0, 1.0), (4.0, 3.0)], 4.0, 0.0, 3.0);
        let value = |p: f32| 10.0 + 100.0 * p;
        let (now, parts) = curve(&frames, 4.0, 1.0, 1.0, value);
        // druga połowa idzie dwa razy szybciej, więc pierwsza rozpędza się do niej i w środku jest odrobinę z tyłu
        assert!(now > 24.0 && now < 10.0 + 100.0 / 6.0, "{now}");
        let (parts, end_at, end) = parts.unwrap();
        assert_eq!(end_at, 3.0);
        assert_eq!(end, 110.0);
        for t in [0.0, 0.5, 1.0, 1.7, 2.9] {
            let want = value(part_at(&frames, 4.0, 1.0 + t));
            assert!(
                (sample(&parts, end_at, end, t) - want).abs() < 1e-3,
                "t={t}"
            );
        }
        // dwukrotne tempo kończy w połowie czasu, a przed początkiem linii wartość stoi
        let (_, fast) = curve(&frames, 4.0, 1.0, 2.0, value);
        assert_eq!(fast.unwrap().1, 1.5);
        let (early, wait) = curve(&frames, 4.0, -0.12, 1.0, value);
        let (wait, _, _) = wait.unwrap();
        assert_eq!(early, 10.0);
        assert_eq!(sample(&wait, 4.12, 110.0, 0.1), 10.0);
        assert_eq!(curve(&frames, 4.0, 1.0, 0.0, value).1, None);
        assert_eq!(curve(&frames, 4.0, 4.5, 1.0, value).0, 110.0);
    }

    #[test]
    fn the_edge_hits_every_word_on_time_and_never_jumps_in_speed_or_goes_back() {
        // słowa nierówne, z pauzą 2,0–2,6 s
        let marks = [(0.0, 0.0), (0.3, 10.0), (1.4, 60.0), (2.0, 80.0), (2.6, 80.0), (3.0, 100.0)];
        let frames = row_frames(&marks, 3.0, 0.0, 100.0);
        let at = |t: f64| f64::from(part_at(&frames, 3.0, t)) * 100.0;
        for (t, px) in marks {
            assert!((at(t) - f64::from(px)).abs() < 1e-3, "t={t}: {}", at(t));
        }
        let speed = |t: f64| (at(t + 5e-4) - at(t - 5e-4)) / 1e-3;
        for i in 1..2990 {
            let t = f64::from(i) / 1000.0 + 5e-4;
            assert!(at(t + 1e-3) >= at(t) - 1e-3, "cofa się w {t}");
            assert!((speed(t + 1e-3) - speed(t)).abs() < 3.0, "szarpie w {t}: {} {}", speed(t), speed(t + 1e-3));
        }
        assert!((at(2.3) - 80.0).abs() < 1e-3);
    }

    #[test]
    fn text_helpers_follow_js() {
        assert_eq!(utf16_byte("żółw", 2), Some(4));
        assert_eq!(utf16_byte("a😀b", 3), Some(5));
        assert_eq!(utf16_byte("ab", 2), Some(2));
        assert_eq!(utf16_byte("ab", 3), None);
        assert_eq!(line_end(10.0, Some(30.0), "krótko"), 15.0);
        assert_eq!(line_end(10.0, None, "x"), 14.0);
        assert_eq!(span(10.0, 10.1, &[]), 0.32);
        assert_eq!(span(10.0, 12.0, &[(2.5, 4)]), 2.5);
        assert!(rtl_first("«שלום»"));
        assert!(!rtl_first("1. hello"));
        assert_eq!(axis_px(&rows(&[], 200.0, 30.0, 8.0), 0, 250.0), 200.0);
        let (offs, refs) = probe_offsets("ab cd", &[(0.0, 0), (0.5, 2), (1.0, 5)]);
        assert_eq!(offs, [2]);
        assert_eq!(refs, [None, Some(0), None]);
    }
}
