// Szkło stylu Clear Glass: tapeta pulpitu widziana przez szyby okna, z załamaniem światła na ich krawędziach.
// Renderer nie rozmywa ani nie załamuje, więc gotowy obraz składa wątek w tle, a okno tylko go kopiuje.
use crate::theme::Rgba;
use crate::ui::{AppWindow, Pane, Theme};
use slint::{ComponentHandle, Image, Model, Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use zenith_player_lib as zp;

/// Prostokąt szyby i promień rogów, w pikselach okna.
type Slab = [f32; 5];

#[derive(Clone, PartialEq)]
struct Job {
    w: usize,
    h: usize,
    scale: f32,
    slabs: Vec<Slab>,
    dark: bool,
    /// Własne barwy użytkownika lekko barwią szkło.
    tint: Option<Rgba>,
    /// Plik tapety i chwila jego zmiany; None to własne tło.
    wall: Option<(PathBuf, SystemTime)>,
    /// Okno jest rozciągane: wystarczy rozmycie z poprzedniego rozmiaru.
    quick: bool,
}

/// Obraz RGB, 3 bajty na piksel.
struct Pic {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

struct Baked {
    scene: SharedPixelBuffer<Rgb8Pixel>,
    corners: SharedPixelBuffer<Rgba8Pixel>,
    frost: Option<SharedPixelBuffer<Rgb8Pixel>>,
}

/// Rozmyte całe zdjęcie, zwykle w połowie wielkości okna, i ile jego pikseli przypada na piksel zdjęcia.
struct Soft {
    pic: Pic,
    per: (f32, f32),
}

/// Przerwa między obrazami w trakcie rozciągania okna: bez niej liczyły się bez końca na czterech rdzeniach.
const PAUSE: Duration = Duration::from_millis(40);

thread_local! {
    static ASKED: RefCell<Option<Job>> = const { RefCell::new(None) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static FROST: RefCell<Image> = RefCell::new(Image::default());
}

/// Bok wycinka rogu w px logicznych; tyle samo ma `Corners` w skins.slint.
const CORNER: f32 = 26.0;
/// O tyle treść jest cofnięta od krawędzi szyby, żeby nie zasłaniała światła na niej.
const INSET: f32 = 2.0;

/// Miejsce na osi obrazu: piksel i ułamek drogi do następnego.
type Spot = (usize, f32);

/// Obraz ma mieć na tej osi co najmniej dwa piksele; za krawędzią powtarza się ostatni.
fn spot(v: f32, n: usize) -> Spot {
    let v = (v - 0.5).clamp(0.0, (n - 1) as f32);
    let i = (v as usize).min(n - 2);
    (i, v - i as f32)
}

fn lum(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

impl Pic {
    /// Barwa w punkcie, 0–255, dwuliniowo i z powtórzoną krawędzią.
    fn at(&self, x: f32, y: f32) -> [f32; 3] {
        let (x, y) = (spot(x, self.w), spot(y, self.h));
        std::array::from_fn(|c| self.mix(x, y, c))
    }

    fn mix(&self, (i, fx): Spot, (j, fy): Spot, c: usize) -> f32 {
        let o = (j * self.w + i) * 3 + c;
        let two = |p: &[u8]| f32::from(p[0]) * (1.0 - fx) + f32::from(p[3]) * fx;
        two(&self.px[o..o + 4]) * (1.0 - fy) + two(&self.px[o + self.w * 3..][..4]) * fy
    }

    /// Rozmyta kopia; brzeg liczy się tylko z tego, co na obrazie jest, więc nie ciemnieje.
    fn blurred(&self, sigma: f32) -> Pic {
        let whole = crate::blur::gauss(&vec![1.0; self.w * self.h], self.w, self.h, sigma);
        let mut px = vec![0; self.px.len()];
        for c in 0..3 {
            let one: Vec<f32> = self.px.iter().skip(c).step_by(3).map(|v| f32::from(*v)).collect();
            let soft = crate::blur::gauss(&one, self.w, self.h, sigma);
            for (i, v) in soft.iter().enumerate() {
                px[i * 3 + c] = (v / whole[i] + 0.5) as u8;
            }
        }
        Pic { px, ..*self }
    }

    /// Jasność, poniżej której leży `part` pikseli prostokąta, 0–1.
    fn level(&self, [x, y, w, h]: [f32; 4], part: f32) -> f32 {
        let (x0, x1) = (x.max(0.0) as usize, ((x + w) as usize).min(self.w));
        let (y0, y1) = (y.max(0.0) as usize, ((y + h) as usize).min(self.h));
        let mut bins = [0usize; 256];
        for y in y0..y1 {
            for p in self.px[(y * self.w + x0.min(x1)) * 3..(y * self.w + x1) * 3].as_chunks::<3>().0 {
                bins[lum(p.map(f32::from)) as usize] += 1;
            }
        }
        let want = (bins.iter().sum::<usize>() as f32 * part) as usize;
        let mut seen = 0;
        let at = bins.iter().position(|n| {
            seen += n;
            seen > want
        });
        at.unwrap_or(255) as f32 / 255.0
    }

    /// Ile drobnych szczegółów: średnia różnica jasności sąsiadów co 3 px.
    fn detail(&self) -> f32 {
        let l = |o: usize| lum([self.px[o], self.px[o + 1], self.px[o + 2]].map(f32::from));
        let (mut sum, mut n) = (0.0, 0.0f32);
        for y in (0..self.h).step_by(3) {
            for x in (0..self.w.saturating_sub(3)).step_by(3) {
                let o = (y * self.w + x) * 3;
                sum += (l(o) - l(o + 9)).abs();
                n += 1.0;
            }
        }
        sum / n.max(1.0) / 255.0
    }
}

/// Krzywa stablicowana od zera: potęgi i wykładnicze liczone osobno dla pikseli zjadały połowę czasu.
struct Curve {
    v: Vec<f32>,
    per: f32,
}

impl Curve {
    fn new(to: f32, n: usize, f: impl Fn(f32) -> f32) -> Self {
        Curve { v: (0..=n).map(|i| f(to * i as f32 / n as f32)).collect(), per: n as f32 / to }
    }

    fn at(&self, x: f32) -> f32 {
        let u = (x * self.per).clamp(0.0, (self.v.len() - 1) as f32);
        let i = (u as usize).min(self.v.len() - 2);
        self.v[i] + (self.v[i + 1] - self.v[i]) * (u - i as f32)
    }
}

/// Światło na krawędzi szyby w zależności od odległości od niej, w pikselach.
struct Lens {
    band: f32,
    push: Curve,
    glow: Curve,
    dark: Curve,
}

impl Lens {
    fn new(band: f32, s: f32) -> Self {
        let curve = |f: &dyn Fn(f32) -> f32| Curve::new(band, (band * 4.0).ceil().max(1.0) as usize, f);
        Lens {
            band,
            // zaokrąglona krawędź działa jak soczewka: im bliżej brzegu, tym głębszy kawałek obrazu widać
            push: curve(&|d| band * (1.0 - d / band).powf(2.4)),
            glow: curve(&|d| (-(d - s).max(0.0) / (5.0 * s)).exp() * 0.20),
            dark: curve(&|d| (-((d / s - 4.5) / 2.4).powi(2)).exp() * 0.07),
        }
    }
}

/// Szyba z dobranym przyciemnieniem albo rozjaśnieniem.
struct Glass {
    slab: Slab,
    veil: f32,
    lens: Lens,
    /// Kolumny, które nie leżą przy pionowych krawędziach.
    calm: std::ops::Range<usize>,
    /// Kolumny po lewej i po prawej od nich, od najbliższej.
    sides: [Vec<Side>; 2],
}

/// Światło i zniekształcenie obrazu w jednym punkcie szyby; same zera to jej głębia.
#[derive(Clone, Copy, Default)]
struct Shine {
    push: f32,
    near: f32,
    dark: f32,
    light: f32,
}

/// Kolumna przy pionowej krawędzi szyby; poza rogami jest taka sama w każdym wierszu.
struct Side {
    soft: [Spot; 3],
    sharp: [Spot; 3],
    shine: Shine,
}

/// Czerwień załamuje się słabiej od niebieskiego i stąd barwna krawędź.
const BEND: [f32; 3] = [0.88, 1.0, 1.14];

/// Odległość od krawędzi (dodatnia w środku) i kierunek do środka.
fn edge([sx, sy, w, h, r]: Slab, x: f32, y: f32) -> (f32, f32, f32) {
    let (dx, dy) = (x - sx - w / 2.0, y - sy - h / 2.0);
    let (qx, qy) = (dx.abs() - (w / 2.0 - r), dy.abs() - (h / 2.0 - r));
    let (nx, ny, n) = match (qx > 0.0, qy > 0.0) {
        (true, true) => {
            let n = (qx * qx + qy * qy).sqrt();
            (qx / n, qy / n, n)
        }
        _ if qx > qy => (1.0, 0.0, qx),
        _ => (0.0, 1.0, qy),
    };
    (r - n, -nx * dx.signum(), -ny * dy.signum())
}

impl Glass {
    /// Najmniejsza odległość od prostych krawędzi; w głębi szyby to wystarcza.
    fn deep(&self, x: f32, y: f32) -> f32 {
        let [sx, sy, w, h, _] = self.slab;
        (x - sx).min(sx + w - x).min(y - sy).min(sy + h - y)
    }
}

impl Soft {
    fn new(photo: &Pic, job: &Job) -> Self {
        let half = 0.5 / cover(photo, job);
        let (w, h) = ((photo.w as f32 * half).ceil().max(2.0) as usize, (photo.h as f32 * half).ceil().max(2.0) as usize);
        let per = (w as f32 / photo.w as f32, h as f32 / photo.h as f32);
        let mut px = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let c = photo.at((x as f32 + 0.5) / per.0, (y as f32 + 0.5) / per.1);
                px.extend(c.map(|v| (v + 0.5) as u8));
            }
        }
        let half = Pic { w, h, px };
        // gładka tapeta zostaje prawie ostra, a pstrokate zdjęcie rozmywa się mocniej, bo tekst na nim ginął
        let busy = ((half.detail() - 0.012) / 0.045).clamp(0.0, 1.0);
        Soft { pic: half.blurred((1.5 + 6.5 * busy) * job.scale), per }
    }

    /// Różnicy rozmycia przy tak bliskim rozmiarze okna nie widać, dopóki krawędź się rusza.
    fn close(&self, photo: &Pic, job: &Job) -> bool {
        (0.7..1.4).contains(&(self.per.0 * cover(photo, job) * 2.0))
    }
}

/// Piksele zdjęcia na piksel okna, przy których zdjęcie zakrywa całe okno.
fn cover(photo: &Pic, job: &Job) -> f32 {
    (photo.w as f32 / job.w as f32).min(photo.h as f32 / job.h as f32)
}

struct Bench<'a> {
    job: &'a Job,
    photo: &'a Pic,
    soft: &'a Soft,
    panes: Vec<Glass>,
    /// Piksele zdjęcia na piksel okna i przesunięcie, przy którym środki się pokrywają.
    k: f32,
    off: (f32, f32),
    /// Miejsce każdej kolumny okna na rozmytym i na ostrym zdjęciu.
    cols: Vec<(Spot, Spot)>,
    /// Cień szyby w szczelinie według odległości, a odblask według kierunku krawędzi przesuniętego o 1.
    shade: Curve,
    glint: Curve,
}

impl<'a> Bench<'a> {
    fn new(photo: &'a Pic, soft: &'a Soft, job: &'a Job) -> Self {
        let (w, h) = (job.w as f32, job.h as f32);
        let k = cover(photo, job);
        let off = ((photo.w as f32 - w * k) / 2.0, (photo.h as f32 - h * k) / 2.0);
        let panes = job.slabs.iter().map(|&slab| {
            let [x, y, w, h, _] = slab;
            let (kx, ky) = soft.per;
            let area = [(off.0 + x * k) * kx, (off.1 + y * k) * ky, w * k * kx, h * k * ky];
            let soft = &soft.pic;
            let veil = match job.dark {
                true => (1.0 - 0.34 / soft.level(area, 0.98).max(0.01)).clamp(0.22, 0.74),
                false => {
                    let low = soft.level(area, 0.02);
                    ((0.70 - low) / (1.0 - low).max(0.01)).clamp(0.30, 0.82)
                }
            };
            let lens = Lens::new((30.0 * job.scale).min(slab[3] / 2.0), job.scale);
            Glass { slab, veil, lens, calm: 0..0, sides: [vec![], vec![]] }
        });
        let panes = panes.collect();
        let (depth, reach) = (if job.dark { 0.30 } else { 0.16 }, 16.0 * job.scale);
        let shade = Curve::new(6.0 * reach, 192, |d| 1.0 - depth * (-d / reach).exp());
        // światło pada z lewej z góry, a słabszy odblask wychodzi po przeciwnej stronie
        let glint = Curve::new(2.0, 256, |f| if f > 1.0 { (f - 1.0).powf(2.2) } else { 0.55 * (1.0 - f).powi(3) });
        let mut made = Bench { job, photo, soft, panes, k, off, cols: vec![], shade, glint };
        made.cols = (0..job.w).map(|x| made.across(x as f32 + 0.5)).collect();
        for i in 0..made.panes.len() {
            (made.panes[i].calm, made.panes[i].sides) = made.sides(&made.panes[i]);
        }
        made
    }

    /// Miejsce współrzędnej x okna na rozmytym i na ostrym zdjęciu.
    fn across(&self, x: f32) -> (Spot, Spot) {
        let x = self.off.0 + x * self.k;
        (spot(x * self.soft.per.0, self.soft.pic.w), spot(x, self.photo.w))
    }

    /// To samo dla współrzędnej y.
    fn down(&self, y: f32) -> (Spot, Spot) {
        let y = self.off.1 + y * self.k;
        (spot(y * self.soft.per.1, self.soft.pic.h), spot(y, self.photo.h))
    }

    fn sides(&self, p: &Glass) -> (std::ops::Range<usize>, [Vec<Side>; 2]) {
        let ([x, y, w, h, _], m) = (p.slab, self.calm(p));
        let col = |v: f32| (v.max(0.0) as usize).min(self.job.w);
        let (from, to) = (col((x + m - 0.5).ceil()), col((x + w - m - 0.5).floor() + 1.0));
        let side = |x: usize| {
            let (x, y) = (x as f32 + 0.5, y + h / 2.0);
            let (d, nx, ny) = edge(p.slab, x, y);
            let shine = self.shine(p, d, nx, ny);
            let at = BEND.map(|bend| self.across(x + nx * shine.push * bend));
            (d >= 0.5).then(|| Side { soft: at.map(|a| a.0), sharp: at.map(|a| a.1), shine })
        };
        if from >= to {
            return (0..0, [vec![], vec![]]);
        }
        (from..to, [(0..from).rev().map_while(side).collect(), (to..self.job.w).map_while(side).collect()])
    }

    /// Od tylu pikseli w głąb szyby nie ma już ani załamania, ani odblasku.
    fn calm(&self, p: &Glass) -> f32 {
        p.lens.band.max(p.slab[4])
    }

    /// Wiersz od kolumny `from`, na którym światło jest wszędzie to samo: głębia szyby albo jej górny lub dolny brzeg.
    fn band(&self, (y, from): (usize, usize), veil: f32, ny: f32, s: Shine, line: &mut Vec<[f32; 3]>, out: &mut [Rgb8Pixel]) {
        let rows = BEND.map(|bend| self.down(y as f32 + 0.5 + ny * s.push * bend));
        let (pic, cols) = (&self.soft.pic, &self.cols[from..from + out.len()]);
        let (first, last) = (cols[0].0.0, cols[cols.len() - 1].0.0 + 1);
        line.clear();
        line.resize(last - first + 1, [0.0; 3]);
        for (c, ((j, f), _)) in rows.into_iter().enumerate() {
            let row = |y: usize| pic.px[(y * pic.w + first) * 3..(y * pic.w + last + 1) * 3].as_chunks::<3>().0;
            for (l, (a, b)) in line.iter_mut().zip(row(j).iter().zip(row(j + 1))) {
                l[c] = f32::from(a[c]) * (1.0 - f) + f32::from(b[c]) * f;
            }
        }
        // bez ostrego obrazu barwy liczą się na pikselach rozmytego, a między nimi jest zwykłe przejście
        if s.near == 0.0 {
            line.iter_mut().for_each(|c| *c = self.lit(*c, veil, s));
        }
        for (n, (out, ((i, f), sharp))) in out.iter_mut().zip(cols).enumerate() {
            let (a, b) = (line[i - first], line[i - first + 1]);
            let mut c: [f32; 3] = std::array::from_fn(|c| a[c] * (1.0 - f) + b[c] * f);
            if s.near > 0.0 {
                let sharp = |i: usize| self.photo.mix(*sharp, rows[i].1, i);
                c = self.lit(std::array::from_fn(|i| c[i] * (1.0 - s.near) + sharp(i) * s.near), veil, s);
            }
            *out = dot(c, from + n, y);
        }
    }

    fn row(&self, y: usize, line: &mut Vec<[f32; 3]>, out: &mut [Rgb8Pixel]) {
        let mid = y as f32 + 0.5;
        let mut panes: Vec<_> = self.panes.iter().filter(|p| !p.calm.is_empty()).collect();
        panes.sort_by_key(|p| p.calm.start);
        let slow = |from: usize, out: &mut [Rgb8Pixel]| {
            for (x, out) in (from..).zip(out) {
                *out = dot(self.pixel(x as f32 + 0.5, mid), x, y);
            }
        };
        let (soft, sharp) = self.down(mid);
        let mut x = 0;
        for p in panes {
            let ([_, top, _, h, _], calm) = (p.slab, p.calm.clone());
            let (d, _, ny) = edge(p.slab, p.slab[0] + p.slab[2] / 2.0, mid);
            let up = (mid - top).min(top + h - mid);
            let [left, right] = &p.sides;
            // szyba nachodząca na poprzednią liczy się piksel po pikselu
            if up < 0.5 || calm.start - left.len() < x {
                continue;
            }
            if up < self.calm(p) {
                slow(x, &mut out[x..calm.start]);
                self.band((y, calm.start), p.veil, ny, self.shine(p, d, 0.0, ny), line, &mut out[calm.clone()]);
                x = calm.end;
                continue;
            }
            slow(x, &mut out[x..calm.start - left.len()]);
            let near = left.iter().zip((0..calm.start).rev()).chain(right.iter().zip(calm.end..));
            for (side, x) in near {
                let c = std::array::from_fn(|i| {
                    let c = self.soft.pic.mix(side.soft[i], soft, i);
                    let n = side.shine.near;
                    if n > 0.0 { c * (1.0 - n) + self.photo.mix(side.sharp[i], sharp, i) * n } else { c }
                });
                out[x] = dot(self.lit(c, p.veil, side.shine), x, y);
            }
            self.band((y, calm.start), p.veil, 0.0, Shine::default(), line, &mut out[calm.clone()]);
            x = calm.end + right.len();
        }
        slow(x, &mut out[x..]);
    }

    /// Barwa za szybą po przyciemnieniu; nasycenie wraca, bo welon by je zjadł.
    fn tone(&self, c: [f32; 3], veil: f32) -> [f32; 3] {
        let g = lum(c);
        let (more, add) = if self.job.dark { (1.45, 0.0) } else { (1.3, 255.0 * veil) };
        let c = c.map(|v| (g + (v - g) * more).clamp(0.0, 255.0) * (1.0 - veil) + add);
        match self.job.tint {
            Some(t) => {
                let t = [t.r, t.g, t.b];
                std::array::from_fn(|i| c[i] * 0.86 + t[i] * 255.0 * if self.job.dark { 0.07 } else { 0.14 })
            }
            None => c,
        }
    }

    fn shine(&self, p: &Glass, d: f32, nx: f32, ny: f32) -> Shine {
        let s = self.job.scale;
        if d >= self.calm(p) {
            return Shine::default();
        }
        let spec = self.glint.at(1.0 + nx * 0.55 + ny * 0.83);
        let rim = (1.6 * s - (d - 0.8 * s).abs()).clamp(0.0, 1.0) * (0.16 + 0.78 * spec);
        Shine {
            push: p.lens.push.at(d),
            near: (1.0 - d / (14.0 * s)).clamp(0.0, 1.0),
            dark: p.lens.dark.at(d) * (1.0 - 0.6 * spec),
            light: (rim + p.lens.glow.at(d) * spec).min(1.0),
        }
    }

    fn lit(&self, c: [f32; 3], veil: f32, s: Shine) -> [f32; 3] {
        self.tone(c, veil).map(|v| {
            let v = v * (1.0 - s.dark);
            v + (255.0 - v) * s.light
        })
    }

    /// Szczelina między szybami: ostra tapeta w ich cieniu.
    fn gap(&self, x: f32, y: f32) -> [f32; 3] {
        let shade: f32 = self.panes.iter().map(|p| self.shade.at(-edge(p.slab, x, y).0)).product();
        let (x, y) = (self.across(x).1, self.down(y).1);
        std::array::from_fn(|i| self.photo.mix(x, y, i) * shade)
    }

    fn pixel(&self, x: f32, y: f32) -> [f32; 3] {
        let Some(p) = self.panes.iter().find(|p| p.deep(x, y) > -0.5) else { return self.gap(x, y) };
        let (d, nx, ny) = edge(p.slab, x, y);
        let inside = (d + 0.5).clamp(0.0, 1.0);
        if inside == 0.0 {
            return self.gap(x, y);
        }
        let s = self.shine(p, d, nx, ny);
        let c = std::array::from_fn(|i| {
            let push = s.push * BEND[i];
            let (x, y) = (self.across(x + nx * push), self.down(y + ny * push));
            let soft = self.soft.pic.mix(x.0, y.0, i);
            if s.near > 0.0 { soft * (1.0 - s.near) + self.photo.mix(x.1, y.1, i) * s.near } else { soft }
        });
        let c = self.lit(c, p.veil, s);
        if inside >= 1.0 {
            return c;
        }
        let out = self.gap(x, y);
        std::array::from_fn(|i| out[i] * (1.0 - inside) + c[i] * inside)
    }

    fn scene(&self) -> SharedPixelBuffer<Rgb8Pixel> {
        let mut buf = SharedPixelBuffer::<Rgb8Pixel>::new(self.job.w as u32, self.job.h as u32);
        let part = self.job.h.div_ceil(4);
        std::thread::scope(|t| {
            for (n, rows) in buf.make_mut_slice().chunks_mut(self.job.w * part).enumerate() {
                t.spawn(move || {
                    let mut line = Vec::new();
                    for (i, row) in rows.chunks_mut(self.job.w).enumerate() {
                        self.row(n * part + i, &mut line, row);
                    }
                });
            }
        });
        buf
    }

    /// Cztery rogi szyby z treścią w jednym obrazie: zakrywają przewijaną treść poza zaokrągleniem.
    fn corners(&self, scene: &SharedPixelBuffer<Rgb8Pixel>) -> SharedPixelBuffer<Rgba8Pixel> {
        let side = (CORNER * self.job.scale).round() as usize;
        let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(2 * side as u32, 2 * side as u32);
        let Some(p) = self.panes.get(1) else { return buf };
        let [x, y, w, h, r] = p.slab;
        let i = INSET * self.job.scale;
        let hole = [x + i, y + i, w - 2.0 * i, h - 2.0 * i, r - i];
        let (x1, y1) = ((x + w).round() as usize, (y + h).round() as usize);
        let (x, y) = (x.round() as usize, y.round() as usize);
        for (n, out) in buf.make_mut_slice().iter_mut().enumerate() {
            let (i, j) = (n % (2 * side), n / (2 * side));
            let at = |i: usize, from: usize, to: usize| if i < side { from + i } else { (to + i).saturating_sub(2 * side) };
            let (px, py) = (at(i, x, x1), at(j, y, y1));
            let Some(c) = scene.as_slice().get(py * self.job.w + px).filter(|_| px < self.job.w) else { continue };
            let a = (0.5 - edge(hole, px as f32 + 0.5, py as f32 + 0.5).0).clamp(0.0, 1.0);
            *out = Rgba8Pixel { r: c.r, g: c.g, b: c.b, a: (a * 255.0) as u8 };
        }
        buf
    }

    /// Mocno rozmyta tapeta pod menu i okienka; mała, bo i tak nie ma na niej szczegółów.
    fn frost(&self) -> SharedPixelBuffer<Rgb8Pixel> {
        let w = 240usize;
        let h = (w * self.job.h / self.job.w).clamp(60, 480);
        let (kx, ky) = (self.job.w as f32 / w as f32, self.job.h as f32 / h as f32);
        let mut px = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let (x, y) = (self.across((x as f32 + 0.5) * kx).0, self.down((y as f32 + 0.5) * ky).0);
                px.extend([0, 1, 2].map(|i| self.soft.pic.mix(x, y, i) as u8));
            }
        }
        let small = Pic { w, h, px }.blurred(5.0);
        let area = [0.0, 0.0, w as f32, h as f32];
        let (low, high) = (small.level(area, 0.02), small.level(area, 0.98));
        let mut buf = SharedPixelBuffer::<Rgb8Pixel>::new(w as u32, h as u32);
        for (out, c) in buf.make_mut_slice().iter_mut().zip(small.px.as_chunks::<3>().0) {
            let veil = match self.job.dark {
                true => (1.0 - 0.20 / high.max(0.01)).clamp(0.45, 0.86),
                false => ((0.86 - low) / (1.0 - low).max(0.01)).clamp(0.5, 0.9),
            };
            let lift = if self.job.dark { [12.0, 13.0, 16.0] } else { [0.0; 3] };
            let c = self.tone(c.map(f32::from), veil);
            let [r, g, b] = std::array::from_fn(|i| (c[i] + lift[i]).min(255.0) as u8);
            *out = Rgb8Pixel { r, g, b };
        }
        buf
    }
}

fn dot(c: [f32; 3], x: usize, y: usize) -> Rgb8Pixel {
    let g = grain(x, y);
    let [r, g, b] = c.map(|v| (v + g) as u8);
    Rgb8Pixel { r, g, b }
}

/// Ziarno poniżej jednego stopnia barwy: bez niego ciemne przejścia miały widoczne pasy.
fn grain(x: usize, y: usize) -> f32 {
    const GRAIN: [f32; 16] = [0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0];
    GRAIN[(y & 3) * 4 + (x & 3)] / 16.0
}

fn bake(photo: &Pic, soft: &Soft, job: &Job) -> Baked {
    let b = Bench::new(photo, soft, job);
    let scene = b.scene();
    Baked { corners: b.corners(&scene), frost: (!job.quick).then(|| b.frost()), scene }
}

/// Własne tło, gdy tapety nie ma: fałdy materiału oświetlone z góry.
fn silk(dark: bool, tint: Option<Rgba>) -> Pic {
    use crate::theme::{mix, rgb};
    let ramp: [Rgba; 5] = match (tint, dark) {
        (None, true) => [0x060e14, 0x0a303a, 0x187074, 0x78c4b4, 0xffe2b4].map(rgb),
        (None, false) => [0x608496, 0x96bec8, 0xc8e0e2, 0xf0f4f0, 0xfffffc].map(rgb),
        (Some(t), true) => [(0.06, 0), (0.30, 0), (0.86, 0), (0.62, 0xffffff), (0.22, 0xffffff)].map(|(k, to)| mix(t, k, rgb(to))),
        (Some(t), false) => [0.78, 0.5, 0.26, 0.1, 0.0].map(|k| mix(t, k, rgb(0xffffff))),
    };
    let (w, h) = (960usize, 540usize);
    let fold = |x: f32, y: f32| {
        let bent = 0.30 * (1.7 * x + 0.6).sin() + 0.16 * (3.1 * x - 1.9 * y + 1.0).sin();
        let u = y * 1.15 - 0.42 * x + bent;
        let wave = |f: f32, a: f32, p: f32| a * (f * u + p + 0.8 * (1.3 * x + f).sin()).sin() / f;
        wave(5.2, 1.0, 0.2) + wave(8.7, 0.55, 1.4) + wave(13.1, 0.30, 2.6)
    };
    let mut px = Vec::with_capacity(w * h * 3);
    let e = 1.0 / h as f32;
    for j in 0..h {
        for i in 0..w {
            let (x, y) = (i as f32 * e, j as f32 * e);
            let at = fold(x, y);
            let (gx, gy) = ((fold(x + e, y) - at) / e, (fold(x, y + e) - at) / e);
            let lit = (0.62 - gx * 0.35 - gy * 0.75) / (gx * gx + gy * gy + 0.55).sqrt();
            let k = (lit / 1.25).clamp(0.0, 1.0) * 4.0;
            let n = (k as usize).min(3);
            let t = k - n as f32;
            let c = mix(ramp[n + 1], t * t * (3.0 - 2.0 * t), ramp[n]);
            px.extend([c.r, c.g, c.b].map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8));
        }
    }
    Pic { w, h, px }
}

/// Plik tapety, którą teraz pokazuje pulpit.
fn wallpaper() -> Option<(PathBuf, SystemTime)> {
    let file = match std::env::var_os("ZENITH_WALLPAPER") {
        Some(p) => PathBuf::from(p),
        None => system_wallpaper()?,
    };
    let time = std::fs::metadata(&file).ok()?.modified().ok()?;
    Some((file, time))
}

#[cfg(windows)]
fn system_wallpaper() -> Option<PathBuf> {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut name = [0u16; 260];
    // SAFETY: bufor ma tyle znaków, ile podaje pierwszy argument
    unsafe {
        SystemParametersInfoW(SPI_GETDESKWALLPAPER, 260, Some(name.as_mut_ptr().cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
    }
    let len = name.iter().position(|c| *c == 0)?;
    // jednolity kolor pulpitu daje pustą nazwę, a stary plik zostaje na dysku
    let own = PathBuf::from(String::from_utf16_lossy(name.get(..len).filter(|n| !n.is_empty())?));
    let shown = PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    Some(if shown.is_file() { shown } else { own })
}

// tapetę czytamy tylko na Windows; macOS i Linux mają własne tło, dopóki ktoś o nią nie poprosi
#[cfg(not(windows))]
fn system_wallpaper() -> Option<PathBuf> {
    None
}

/// Tapeta zmniejszona do 1920 px; kopia leży w pamięci podręcznej, bo oryginał bywa zdjęciem na 50 MB.
fn read((file, time): &(PathBuf, SystemTime)) -> Option<Pic> {
    use std::hash::{Hash, Hasher};
    let mut key = std::collections::hash_map::DefaultHasher::new();
    (file, time).hash(&mut key);
    let name = format!("pane-{:016x}.jpg", key.finish());
    let dir = zp::host::cache_dir().ok();
    let kept = dir.as_ref().map(|d| d.join(&name));
    let small = kept.as_ref().and_then(|p| image::open(p).ok()).map(|i| i.into_rgb8()).or_else(|| {
        let full = image::ImageReader::open(file).ok()?.with_guessed_format().ok()?.decode().ok()?;
        let small = if full.width() > 1920 { full.thumbnail(1920, 1920).into_rgb8() } else { full.into_rgb8() };
        if let Some((d, p)) = dir.as_ref().zip(kept.as_ref()) {
            for old in std::fs::read_dir(d).into_iter().flatten().flatten() {
                if old.file_name().to_string_lossy().starts_with("pane-") {
                    let _ = std::fs::remove_file(old.path());
                }
            }
            let out = std::fs::File::create(p).ok().map(std::io::BufWriter::new);
            // niezapisana kopia to tylko dłuższy następny start
            let _ = out.map(|o| image::codecs::jpeg::JpegEncoder::new_with_quality(o, 90).encode_image(&small));
        }
        Some(small)
    })?;
    let (w, h) = (small.width() as usize, small.height() as usize);
    (w > 1 && h > 1).then(|| Pic { w, h, px: small.into_raw() })
}

fn load(job: &Job) -> Pic {
    job.wall.as_ref().and_then(read).unwrap_or_else(|| silk(job.dark, job.tint))
}

fn show(w: &AppWindow, b: Baked) {
    let p = w.global::<Pane>();
    p.set_scene(Image::from_rgb8(b.scene));
    p.set_corners(Image::from_rgba8(b.corners));
    let Some(frost) = b.frost.map(Image::from_rgb8) else { return };
    FROST.set(frost.clone());
    w.global::<Theme>().set_frost(frost.clone());
    crate::mini::refrost(&frost);
    crate::overlay::refrost(&frost);
}

/// Rozmyta tapeta dla okien, które powstają później.
pub fn frost() -> Image {
    FROST.with_borrow(Clone::clone)
}

type Kept = (Arc<Pic>, Arc<Soft>);

fn start(weak: slint::Weak<AppWindow>, job: Job, kept: Option<Kept>) {
    BUSY.set(true);
    zp::rt::spawn_blocking(move || {
        let (photo, soft) = kept.unzip();
        let photo = photo.unwrap_or_else(|| Arc::new(load(&job)));
        let soft = soft.filter(|s| job.quick && s.close(&photo, &job)).unwrap_or_else(|| Arc::new(Soft::new(&photo, &job)));
        let made = bake(&photo, &soft, &job);
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(w) = weak.upgrade().filter(|_| ASKED.with_borrow(Option::is_some)) {
                show(&w, made);
            }
            if job.quick {
                slint::Timer::single_shot(PAUSE, move || next(weak, job, (photo, soft)));
            } else {
                next(weak, job, (photo, soft));
            }
        });
    });
}

/// Rozmiar mógł się zmienić, gdy obraz się liczył; następny powstaje z tego samego zdjęcia.
fn next(weak: slint::Weak<AppWindow>, job: Job, kept: Kept) {
    BUSY.set(false);
    if let Some(want) = ASKED.with_borrow(Clone::clone).filter(|want| *want != job) {
        let same = (&want.wall, want.dark, want.tint) == (&job.wall, job.dark, job.tint);
        start(weak, want, same.then_some(kept));
    }
}

/// Szkło dla obecnych wymiarów, barw i tapety; bez zmian nic nie robi.
pub fn refresh(w: &AppWindow) {
    let g = w.global::<Theme>();
    if g.get_look() != "glass" {
        if ASKED.take().is_some() {
            let p = w.global::<Pane>();
            p.set_scene(Image::default());
            p.set_corners(Image::default());
            FROST.take();
            g.set_frost(Image::default());
        }
        return;
    }
    let size = w.window().size();
    // na scenie odtwarzacza i na szkle Windows szyb nie ma, a wracają w tym samym układzie
    if !g.get_scenic() || size.width < 64 || size.height < 64 {
        return;
    }
    let quick = crate::stretch::going() && ASKED.with_borrow(Option::is_some);
    if quick {
        let weak = w.as_weak();
        crate::stretch::settle(("pane", 0), move || {
            if let Some(w) = weak.upgrade() {
                refresh(&w);
            }
        });
    }
    let scale = w.window().scale_factor();
    let flat: Vec<f32> = w.get_panes().iter().map(|v| v * scale).collect();
    let mirrored = g.get_rtl();
    let slabs = flat.as_chunks::<5>().0.iter().filter(|s| s[2] > 1.0 && s[3] > 1.0).map(|&[x, y, w, h, r]| {
        let x = if mirrored { size.width as f32 - x - w } else { x };
        [x, y, w, h, r.min(h / 2.0).min(w / 2.0)]
    });
    let of = |c: slint::Color| crate::theme::rgb(u32::from(c.red()) << 16 | u32::from(c.green()) << 8 | u32::from(c.blue()));
    let job = Job {
        w: size.width as usize,
        h: size.height as usize,
        scale,
        slabs: slabs.collect(),
        dark: g.get_dark(),
        tint: g.get_tinted().then(|| of(g.get_accent_2())),
        // pytanie o tapetę to plik i wywołanie systemu, a rozmiar zmienia się 200 razy na sekundę
        wall: if quick { ASKED.with_borrow(|a| a.as_ref().and_then(|a| a.wall.clone())) } else { wallpaper() },
        quick,
    };
    if ASKED.with_borrow(|a| a.as_ref() == Some(&job)) {
        return;
    }
    ASKED.set(Some(job.clone()));
    if !BUSY.get() {
        start(w.as_weak(), job, None);
    }
}

pub fn install(w: &AppWindow) {
    let weak = w.as_weak();
    w.global::<Pane>().on_needed(move || {
        if let Some(w) = weak.upgrade() {
            refresh(&w);
        }
    });
    refresh(w);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(dark: bool) -> Job {
        let slabs = vec![[10.0, 10.0, 140.0, 380.0, 24.0], [160.0, 62.0, 430.0, 230.0, 24.0]];
        Job { w: 600, h: 400, scale: 1.0, slabs, dark, tint: None, wall: None, quick: false }
    }

    fn made(photo: &Pic, job: &Job) -> Baked {
        bake(photo, &Soft::new(photo, job), job)
    }

    fn flat(v: u8) -> Pic {
        Pic { w: 64, h: 64, px: vec![v; 64 * 64 * 3] }
    }

    /// Kontrast tekstu z ink o kryciu `a` na barwie `bg` (szarość 0–1).
    fn contrast(ink: f32, a: f32, bg: f32) -> f32 {
        let y = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let (t, b) = (y(ink * a + bg * (1.0 - a)), y(bg));
        (t.max(b) + 0.05) / (t.min(b) + 0.05)
    }

    #[test]
    fn text_stays_readable_on_the_worst_wallpaper() {
        for (dark, worst, ink) in [(true, 255, 1.0), (false, 0, 0.04)] {
            let b = made(&flat(worst), &job(dark));
            for (at, name) in [(200 * 600 + 375, "treść"), (200 * 600 + 80, "menu")] {
                let bg = f32::from(b.scene.as_slice()[at].g) / 255.0;
                assert!(contrast(ink, 1.0, bg) >= 7.0, "{name} dark={dark}: {bg}");
                assert!(contrast(ink, 0.70, bg) >= 4.5, "cichy tekst, {name} dark={dark}: {bg}");
            }
            let f = f32::from(b.frost.as_ref().unwrap().as_slice()[5000].g) / 255.0;
            assert!(contrast(ink, 0.70, f) >= 4.5, "okienko dark={dark}: {f}");
        }
    }

    #[test]
    fn edges_catch_light_and_gaps_show_the_wallpaper() {
        let b = made(&flat(90), &job(true));
        let at = |x: usize, y: usize| b.scene.as_slice()[y * 600 + x].g;
        // górna krawędź szyby jaśnieje, środek jest ciemniejszy od tapety, a daleka szczelina ma prawie jej barwę
        assert!(at(375, 62) > 130, "{}", at(375, 62));
        assert!(at(375, 180) < 80, "{}", at(375, 180));
        assert!(at(596, 396) > 70 && at(596, 396) <= 91, "{}", at(596, 396));
    }

    #[test]
    fn corners_hide_only_what_sticks_out() {
        let b = made(&flat(90), &job(true));
        let at = |x: usize, y: usize| b.corners.as_slice()[y * 52 + x].a;
        assert_eq!([at(0, 0), at(51, 0), at(0, 51), at(51, 51)], [255; 4]);
        assert_eq!([at(25, 25), at(26, 26)], [0; 2]);
    }

    #[test]
    fn a_row_is_the_same_as_its_pixels() {
        let photo = silk(true, None);
        for (dark, w) in [(true, 600), (false, 613)] {
            let (job, first) = (Job { w, ..job(dark) }, job(dark));
            // rozmycie z innego rozmiaru, jak w trakcie rozciągania okna
            let soft = Soft::new(&photo, &first);
            let b = Bench::new(&photo, &soft, &job);
            let scene = b.scene();
            assert!(b.panes.iter().all(|p| !p.calm.is_empty() && p.sides.iter().all(|s| s.len() > 20)));
            for (i, got) in scene.as_slice().iter().enumerate() {
                let (x, y) = (i % w, i / w);
                let want = b.pixel(x as f32 + 0.5, y as f32 + 0.5).map(|v| v + grain(x, y));
                let far = |g: u8, w: f32| (f32::from(g) + 0.5 - w).abs() > 2.0;
                assert!(!(far(got.r, want[0]) || far(got.g, want[1]) || far(got.b, want[2])), "{x} {y}: {got:?} {want:?}");
            }
        }
    }
}
