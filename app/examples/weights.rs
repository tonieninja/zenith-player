// Czy waga czcionki systemowej dochodzi do renderera: suma krycia napisu dla wag 400/600/700; [rodzina…]
use slint::ComponentHandle;
use zenith::ui::TextTile;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let families: Vec<String> = std::env::args().skip(1).collect();
    if let Ok(path) = std::env::var("ZENITH_FONT_FILE") {
        use slint::fontique_012::fontique;
        let data = std::fs::read(path)?;
        let mut c = slint::fontique_012::shared_collection();
        for (id, infos) in c.register_fonts(fontique::Blob::new(std::sync::Arc::new(data)), None) {
            let name = c.family_name(id).unwrap_or("?").to_string();
            for i in infos {
                println!(
                    "{name}: waga {:?}, osie {:?}",
                    i.weight(),
                    i.axes()
                        .iter()
                        .map(|a| (a.tag, a.min, a.default, a.max))
                        .collect::<Vec<_>>()
                );
            }
        }
    }
    let tile = i_slint_backend_winit::offscreen(TextTile::new)?;
    tile.set_text("Explore Library Settings".into());
    tile.set_font_size(14.0);
    for family in &families {
        tile.set_family(family.as_str().into());
        let mut line = format!("{family:32}");
        for weight in [400, 600, 700] {
            tile.set_weight(weight);
            tile.window().set_size(slint::LogicalSize::new(
                tile.get_text_w(),
                tile.get_text_h(),
            ));
            let shot = tile.window().take_snapshot()?;
            let ink: u64 = shot.as_slice().iter().map(|p| u64::from(p.a)).sum();
            line += &format!("  {weight}: {:6} ({:.0} px)", ink / 255, tile.get_text_w());
        }
        println!("{line}");
        if let Ok(out) = std::env::var("ZENITH_WEIGHT_PNG") {
            tile.set_text("Explore".into());
            tile.set_weight(600);
            tile.window().set_size(slint::LogicalSize::new(
                tile.get_text_w(),
                tile.get_text_h(),
            ));
            let shot = tile.window().take_snapshot()?;
            let img =
                image::RgbaImage::from_raw(shot.width(), shot.height(), shot.as_bytes().to_vec())
                    .ok_or("bufor")?;
            img.save(out)?;
            tile.set_text("Explore Library Settings".into());
        }
    }
    Ok(())
}
