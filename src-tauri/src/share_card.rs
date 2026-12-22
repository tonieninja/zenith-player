//! Karta utworu zapisana w Pobranych: gotowy PNG albo GIF złożony z klatek narysowanych w oknie.
use std::collections::HashMap;
use tauri::ipc::{InvokeBody, Request};

const MAX_SIDE: usize = 1080;
const MAX_FRAMES: usize = 120;

pub struct Shape {
    pub w: usize,
    pub h: usize,
    /// Pas pełnej szerokości, który zmienia się między klatkami: wiersz początkowy i wysokość.
    pub band: (usize, usize),
    pub delay_cs: u16,
}

/// Pierwsza klatka jest cała, następne to sam pas; jedna paleta, żeby na jego krawędzi nie skakał kolor.
fn gif(rgba: &[u8], s: &Shape) -> Result<Vec<u8>, String> {
    let (full, band) = (s.w * s.h * 4, s.w * s.band.1 * 4);
    let fits = (1..=MAX_SIDE).contains(&s.w)
        && (1..=MAX_SIDE).contains(&s.h)
        && s.band.1 > 0
        && s.band.0 + s.band.1 <= s.h;
    if !fits || rgba.len() < full || !(rgba.len() - full).is_multiple_of(band) {
        return Err("bad frames".into());
    }
    let (first, rest) = rgba.split_at(full);
    if rest.len() / band >= MAX_FRAMES {
        return Err("too many frames".into());
    }
    let colors = color_quant::NeuQuant::new(3, 256, first);
    let index = |px: &[u8]| -> Vec<u8> {
        px.as_chunks::<4>()
            .0
            .iter()
            .map(|p| colors.index_of(p) as u8)
            .collect()
    };
    let mut out = Vec::new();
    let err = |e: gif::EncodingError| e.to_string();
    let mut enc = gif::Encoder::new(&mut out, s.w as u16, s.h as u16, &colors.color_map_rgb())
        .map_err(err)?;
    enc.set_repeat(gif::Repeat::Infinite).map_err(err)?;
    let frames = std::iter::once((first, 0, s.h))
        .chain(rest.chunks_exact(band).map(|b| (b, s.band.0, s.band.1)));
    for (px, top, height) in frames {
        enc.write_frame(&gif::Frame {
            delay: s.delay_cs,
            top: top as u16,
            width: s.w as u16,
            height: height as u16,
            buffer: index(px).into(),
            ..gif::Frame::default()
        })
        .map_err(err)?;
    }
    drop(enc);
    Ok(out)
}

/// Nowy plik w Pobranych: z kształtem `body` to surowe klatki RGBA na GIF, bez niego gotowy PNG.
pub fn save(name: &str, body: &[u8], gif_shape: Option<&Shape>) -> Result<String, String> {
    if let Some(shape) = gif_shape {
        return crate::export_file::save(name, "gif", &gif(body, shape)?);
    }
    if !body.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("not a png".into());
    }
    crate::export_file::save(name, "png", body)
}

/// Nagłówek `card` niesie nazwę i wymiary, treść żądania surowe bajty.
#[tauri::command(async)]
pub fn save_share_card(request: Request<'_>) -> Result<String, String> {
    let InvokeBody::Raw(body) = request.body() else {
        return Err("bad body".into());
    };
    let head = request.headers().get("card").ok_or("no header")?;
    let head: HashMap<_, _> = url::form_urlencoded::parse(head.as_bytes()).collect();
    let num = |k: &str| head.get(k).and_then(|v| v.parse::<u16>().ok()).unwrap_or(0);
    let side = |k: &str| usize::from(num(k));
    let name = head.get("name").map_or("Zenith", |n| n);
    let shape = head.get("kind").is_some_and(|k| k == "gif").then(|| Shape {
        w: side("w"),
        h: side("h"),
        band: (side("y"), side("band")),
        delay_cs: num("delay"),
    });
    save(name, body, shape.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gif_keeps_the_first_frame_whole_and_then_only_the_moving_band() {
        let shape = |band| Shape {
            w: 4,
            h: 6,
            band,
            delay_cs: 8,
        };
        let px = |c: [u8; 4], n: usize| c.repeat(n);
        let (red, blue) = ([220, 20, 30, 255], [20, 40, 220, 255]);
        let frames = [px(red, 16), px(blue, 8), px(red, 8), px(blue, 8)].concat();
        let bytes = gif(&frames, &shape((4, 2))).unwrap();

        let mut opts = gif::DecodeOptions::new();
        opts.set_color_output(gif::ColorOutput::RGBA);
        let mut d = opts.read_info(&bytes[..]).unwrap();
        assert_eq!((d.width(), d.height()), (4, 6));
        let mut seen = Vec::new();
        while let Some(f) = d.read_next_frame().unwrap() {
            seen.push((f.top, f.height, f.delay, f.buffer[0] > f.buffer[2]));
        }
        assert_eq!(seen, [(0, 6, 8, true), (4, 2, 8, true), (4, 2, 8, false)]);
        assert_eq!(d.repeat(), gif::Repeat::Infinite);

        assert!(gif(&frames[..50], &shape((4, 2))).is_err());
        assert!(gif(&frames, &shape((5, 2))).is_err());
        assert!(gif(&frames, &shape((4, 0))).is_err());
    }
}
