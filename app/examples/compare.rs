// Porównanie zrzutu z wzorcem: compare wzorzec.png zrzut.png [różnica.png]; różnica to mapa |Δ| ×4 w skali szarości.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [a, b, rest @ ..] = args.as_slice() else {
        eprintln!("użycie: compare wzorzec.png zrzut.png [różnica.png]");
        std::process::exit(2);
    };
    let a = image::open(a).expect("wzorzec").to_rgb8();
    let b = image::open(b).expect("zrzut").to_rgb8();
    if a.dimensions() != b.dimensions() {
        println!(
            "rozmiar: wzorzec {:?}, zrzut {:?}",
            a.dimensions(),
            b.dimensions()
        );
        std::process::exit(1);
    }
    let (w, h) = a.dimensions();
    let mut sum = 0u64;
    let mut off = 0u64;
    let mut map = image::GrayImage::new(w, h);
    for (x, y, p) in a.enumerate_pixels() {
        let q = b.get_pixel(x, y);
        let d = (0..3).map(|i| p[i].abs_diff(q[i])).max().unwrap_or(0);
        sum += d as u64;
        // 24/255 to próg, poniżej którego różnica ginie w antyaliasingu i ditheringu
        off += (d > 24) as u64;
        map.put_pixel(x, y, image::Luma([d.saturating_mul(4)]));
    }
    let n = (w * h) as f64;
    println!(
        "średnia |Δ| {:.2}, piksele z Δ>24: {:.2}%",
        sum as f64 / n,
        off as f64 * 100.0 / n
    );
    if let Some(out) = rest.first() {
        map.save(out).expect("zapis różnicy");
    }
}
