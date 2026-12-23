//! Podsumowanie jako paragon: papier z listą utworów i sumą na dole.
use super::*;

const W: f32 = 720.0;
/// Tło wokół papieru, żeby zdjęcie nie zlewało się z białym czatem.
const EDGE: f32 = 40.0;
const IN: f32 = EDGE + 44.0;
const ROWS: usize = 10;
const TOOTH: f32 = 16.0;

/// Napisy i wysokości kresek; reszta to samo rysowanie, już poza wątkiem okna.
pub struct Receipt {
    inks: Vec<Ink>,
    rules: Vec<f32>,
    code: f32,
    height: f32,
    seed: u64,
}

fn dark(a: f32) -> slint::Color {
    slint::Color::from_argb_f32(a, 0.11, 0.1, 0.09)
}

pub fn texts(r: &Value, title: &str) -> Result<Receipt, String> {
    let lang = zp::innertube::native_lang();
    let num = |v: &Value| crate::icu::grouped(v.as_u64().unwrap_or(0), &lang);
    let (mid, right, full) = (W / 2.0, W - IN, W - 2.0 * IN);
    let mut pen = Pen::new(1.0)?;
    let mut rules = Vec::new();
    pen.font(44.0, 800, dark(1.0));
    pen.put("Z E N I T H", mid, 150.0, 0.5);
    pen.font(26.0, 600, dark(0.65));
    pen.fit(title, mid, 196.0, full, 0.5);
    rules.push(226.0);
    let mut y = 272.0;
    for (i, t) in r["topTracks"].as_array().into_iter().flatten().take(ROWS).enumerate() {
        let count = format!("×{}", num(&t["plays"]));
        pen.font(25.0, 700, dark(1.0));
        let room = full - pen.width(&count) - 20.0;
        pen.put(&count, right, y, 1.0);
        pen.fit(&format!("{}. {}", i + 1, t["title"].as_str().unwrap_or("")), IN, y, room, 0.0);
        pen.font(20.0, 500, dark(0.6));
        pen.fit(t["artist"].as_str().unwrap_or(""), IN, y + 28.0, room, 0.0);
        y += 68.0;
    }
    rules.push(y - 24.0);
    y += 22.0;
    for (key, label) in
        [("plays", "recapPlays"), ("tracks", "recapTracks"), ("artists", "recapArtists"), ("streak", "recapStreak")]
    {
        pen.font(23.0, 700, dark(1.0));
        let count = num(&r[key]);
        let room = full - pen.width(&count) - 20.0;
        pen.put(&count, right, y, 1.0);
        pen.font(23.0, 500, dark(0.75));
        pen.fit(&tr(label), IN, y, room, 0.0);
        y += 38.0;
    }
    rules.push(y - 10.0);
    y += 46.0;
    // suma na dole jest największa, jak na prawdziwym paragonie
    pen.font(46.0, 800, dark(1.0));
    let sum = num(&r["minutes"]);
    let room = full - pen.width(&sum) - 20.0;
    pen.put(&sum, right, y, 1.0);
    pen.font(28.0, 700, dark(1.0));
    pen.fit(&tr("recapMinutes"), IN, y, room, 0.0);
    let code = y + 36.0;
    pen.font(20.0, 600, dark(0.6));
    pen.put("zenithplayer.me", mid, code + 118.0, 0.5);
    let seed = title.bytes().fold(r["minutes"].as_u64().unwrap_or(0), |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    Ok(Receipt { inks: pen.out, rules, code, height: code + 118.0 + 40.0 + TOOTH + EDGE, seed })
}

/// Papier z ząbkami u góry i u dołu, jak urwany z rolki.
fn paper(h: f32) -> Option<Path> {
    let teeth = ((W - 2.0 * EDGE) / TOOTH) as usize;
    let mut p = PathBuilder::new();
    let x = |i: usize| EDGE + i as f32 * TOOTH;
    let dip = |i: usize| if i.is_multiple_of(2) { 0.0 } else { TOOTH * 0.7 };
    p.move_to(x(0), EDGE);
    (1..=teeth).for_each(|i| p.line_to(x(i), EDGE + dip(i)));
    (0..=teeth).rev().for_each(|i| p.line_to(x(i), h - EDGE - dip(i)));
    p.close();
    p.finish()
}

fn draw(r: &Receipt) -> Option<Pixmap> {
    let mut map = Pixmap::new(W as u32, r.height.ceil() as u32)?;
    backdrop(&mut map, 0.55, 0.0);
    let fill = |map: &mut Pixmap, path: &Path, c: Color| {
        map.fill_path(path, &ink(Shader::SolidColor(c)), FillRule::Winding, Transform::identity(), None);
    };
    fill(&mut map, &paper(r.height)?, Color::from_rgba8(0xf7, 0xf4, 0xec, 255));
    let black = |a: f32| tone(dark(a));
    for y in &r.rules {
        let mut x = IN;
        while x < W - IN {
            fill(&mut map, &round_rect(x, *y, 9.0, 2.0, 1.0)?, black(0.45));
            x += 16.0;
        }
    }
    // kreski są ozdobą: ten sam okres daje te same, ale niczego nie kodują
    let (mut x, mut bits) = (IN, r.seed | 1);
    while x < W - IN - 6.0 {
        let wide = 2.0 + (bits & 3) as f32;
        fill(&mut map, &round_rect(x, r.code, wide, 76.0, 0.0)?, black(1.0));
        x += wide + 2.0 + (bits >> 2 & 3) as f32;
        bits = bits.rotate_right(5).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    }
    stamp(&mut map, &r.inks);
    Some(map)
}

/// Do schowka albo do wskazanego pliku; ścieżka tylko po zapisie, None po skopiowaniu i po zamknięciu okna wyboru.
pub fn finish(r: Receipt, copy: bool, title: &str) -> Result<Option<String>, String> {
    let map = draw(&r).ok_or("no image")?;
    // do testów na ukrytym pulpicie: bez schowka i bez okna zapisu
    if let Ok(p) = std::env::var("ZENITH_RECEIPT") {
        return std::fs::write(p, png(&map)?).map(|_| None).map_err(|e| e.to_string());
    }
    if copy {
        return to_clipboard(map).then_some(None).ok_or_else(|| "clipboard".into());
    }
    zp::image_file(&format!("Zenith {title}"), &png(&map)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_paper_grows_with_the_list_and_has_torn_edges() {
        let r = Receipt { inks: Vec::new(), rules: vec![200.0], code: 300.0, height: 500.0, seed: 7 };
        let map = draw(&r).unwrap();
        let red = |x: u32, y: u32| map.pixel(x, y).unwrap().red();
        assert_eq!((map.width(), map.height()), (720, 500));
        assert!(red(360, 150) > 240 && red(10, 150) < 40, "papier na ciemnym tle");
        assert!(red(88, 201) < 180 && red(IN as u32 + 1, 330) < 60, "kreska i kod");
        assert!(png(&map).unwrap().starts_with(b"\x89PNG"));
    }
}
