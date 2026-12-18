// Kafelek wiersza tekstu narysowany poza ekranem: czas, wymiary i PNG do obejrzenia; [tekst] [skala] [plik]
use slint::ComponentHandle;
use zenith::ui::LyricTile;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let text = args.next().unwrap_or_else(|| {
        "Zażółć gęślą jaźń, ten wiersz jest dłuższy niż jedna linia ekranu".into()
    });
    let scale: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1.5);
    let out = args.next().unwrap_or_else(|| "tile.png".into());
    let t0 = std::time::Instant::now();
    let tile = i_slint_backend_winit::offscreen(LyricTile::new)?;
    tile.window()
        .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
    tile.set_text(text.into());
    tile.set_wrap_width(560.0);
    let h = tile.get_text_height();
    tile.window().set_size(slint::LogicalSize::new(560.0, h));
    let t1 = std::time::Instant::now();
    let shot = tile.window().take_snapshot()?;
    let t2 = std::time::Instant::now();
    let opaque = shot.as_slice().iter().filter(|p| p.a > 0).count();
    println!(
        "{}x{} px, wysokość {h} px log., kryjących {opaque}, utworzenie {:?}, rysowanie {:?}",
        shot.width(),
        shot.height(),
        t1 - t0,
        t2 - t1
    );
    // podgląd na tle aplikacji (#0e1017), bo biały tekst na przezroczystym jest niewidoczny
    let bg = [0x0e_u32, 0x10, 0x17];
    let rgb: Vec<u8> = shot
        .as_slice()
        .iter()
        .flat_map(|p| {
            let a = u32::from(p.a);
            [p.r, p.g, p.b]
                .into_iter()
                .zip(bg)
                .map(move |(c, b)| ((u32::from(c) * a + b * (255 - a)) / 255) as u8)
        })
        .collect();
    image::save_buffer(
        &out,
        &rgb,
        shot.width(),
        shot.height(),
        image::ColorType::Rgb8,
    )?;
    Ok(())
}
