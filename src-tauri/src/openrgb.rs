//! Światła komputera w rytm muzyki przez OpenRGB: kolor z okładki, jasność z basu, po pauzie wraca stary tryb.
// całe urządzenie świeci jednym kolorem; strefy osobno dojdą, gdy ktoś poprosi o fale

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

const PORT: u16 = 6742;
const COUNT: u32 = 0;
const DATA: u32 = 1;
const NAME: u32 = 50;
const LEDS: u32 = 1050;
const CUSTOM: u32 = 1100;
const MODE: u32 = 1101;
const MAX_BODY: usize = 4 << 20;
const MAX_DEVICES: u32 = 64;
// klawiatury po USB nie nadążają za szybszym tempem i zbierają opóźnienie
const FRAME: Duration = Duration::from_millis(40);
const RETRY: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, PartialEq)]
struct Want {
    on: bool,
    playing: bool,
    color: [u8; 3],
    pulse: bool,
}

static WANT: Mutex<Want> = Mutex::new(Want {
    on: false,
    playing: false,
    color: [0; 3],
    pulse: true,
});
static CHANGED: Condvar = Condvar::new();
static STARTED: std::sync::Once = std::sync::Once::new();
// światła mają kolor muzyki, a stary tryb jeszcze nie wrócił
static LIT: AtomicBool = AtomicBool::new(false);

/// Ustawienie z okna; wątek rusza przy pierwszym włączeniu i śpi, gdy nic nie gra.
pub fn lights(on: bool, playing: bool, color: [u8; 3], pulse: bool) {
    let new = Want {
        on,
        playing,
        color,
        pulse,
    };
    let mut w = WANT.lock().unwrap_or_else(|e| e.into_inner());
    if *w == new {
        return;
    }
    *w = new;
    drop(w);
    CHANGED.notify_all();
    if on {
        STARTED.call_once(|| {
            let _ = std::thread::Builder::new()
                .name("openrgb".into())
                .spawn(|| loop {
                    let active = |w: &mut Want| !(w.on && w.playing);
                    let guard = WANT.lock().unwrap_or_else(|e| e.into_inner());
                    drop(CHANGED.wait_while(guard, active));
                    let played = play(PORT);
                    LIT.store(false, Ordering::SeqCst);
                    if let Err(e) = played {
                        crate::diag::debug(format!("[Zenith] openrgb: {e}"));
                        std::thread::sleep(RETRY);
                    }
                });
        });
    }
}

/// Przy wyjściu z programu: bez tego światła zostałyby w kolorze ostatniej okładki. Najwyżej pół sekundy.
pub fn quit() {
    lights(false, false, [0; 3], true);
    let until = Instant::now() + Duration::from_millis(500);
    while LIT.load(Ordering::SeqCst) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn want() -> Want {
    *WANT.lock().unwrap_or_else(|e| e.into_inner())
}

fn play(port: u16) -> Result<(), String> {
    let mut link = Link::open(port)?;
    let lamps = link.lamps()?;
    if lamps.is_empty() {
        return Err("no lights".into());
    }
    LIT.store(true, Ordering::SeqCst);
    for l in &lamps {
        link.send(l.id, CUSTOM, &[])?;
    }
    let (mut glow, mut last) = (0.0f32, None);
    loop {
        let at = Instant::now();
        let w = want();
        if !(w.on && w.playing) {
            break;
        }
        glow = match w.pulse {
            true => pulse(glow, &crate::native_audio::vis::spectrum()),
            false => 1.0,
        };
        let rgb = w.color.map(|c| (f32::from(c) * glow).round() as u8);
        if last != Some(rgb) {
            for l in &lamps {
                link.send(l.id, LEDS, &colors(&vec![rgb; l.leds]))?;
            }
            last = Some(rgb);
        }
        std::thread::sleep(FRAME.saturating_sub(at.elapsed()));
    }
    for l in &lamps {
        if let Some(m) = &l.mode {
            link.send(l.id, MODE, m)?;
        }
        link.send(l.id, LEDS, &l.before)?;
    }
    Ok(())
}

/// Uderzenie zapala od razu, a gaśnie łagodnie; cisza zostawia ćwierć jasności.
fn pulse(before: f32, bands: &[u8]) -> f32 {
    let bass = bands.iter().take(6).map(|b| f32::from(*b)).sum::<f32>() / (6.0 * 255.0);
    (0.25 + 0.75 * bass * bass).max(before * 0.86).min(1.0)
}

fn sized(body: &[u8]) -> Vec<u8> {
    let mut out = (body.len() as u32 + 4).to_le_bytes().to_vec();
    out.extend_from_slice(body);
    out
}

fn colors(leds: &[[u8; 3]]) -> Vec<u8> {
    let mut b = (leds.len() as u16).to_le_bytes().to_vec();
    for [r, g, bl] in leds {
        b.extend_from_slice(&[*r, *g, *bl, 0]);
    }
    sized(&b)
}

struct Lamp {
    id: u32,
    leds: usize,
    // gotowe pakiety, które przywracają tryb i kolory sprzed muzyki
    mode: Option<Vec<u8>>,
    before: Vec<u8>,
}

struct Reader<'a>(&'a [u8], usize);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let b = self.0.get(self.1..self.1.checked_add(n)?)?;
        self.1 += n;
        Some(b)
    }
    fn short(&mut self) -> Option<usize> {
        self.take(2)
            .map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
    }
    fn text(&mut self) -> Option<()> {
        let n = self.short()?;
        self.take(n).map(|_| ())
    }
}

/// Opis urządzenia w wersji 0 protokołu: tę wersję zna każde wydanie, a nam wystarczą tryb i liczba diod.
fn lamp(id: u32, body: &[u8]) -> Option<Lamp> {
    let mut r = Reader(body, 0);
    r.take(8)?;
    for _ in 0..5 {
        r.text()?;
    }
    let modes = r.short()?;
    let active: [u8; 4] = r.take(4)?.try_into().ok()?;
    let mut mode = None;
    for i in 0..modes {
        let from = r.1;
        r.text()?;
        r.take(9 * 4)?;
        let n = r.short()?;
        r.take(n * 4)?;
        if i32::try_from(i) == Ok(i32::from_le_bytes(active)) {
            mode = Some(sized(&[&active[..], &body[from..r.1]].concat()));
        }
    }
    for _ in 0..r.short()? {
        r.text()?;
        r.take(4 * 4)?;
        let n = r.short()?;
        r.take(n)?;
    }
    for _ in 0..r.short()? {
        r.text()?;
        r.take(4)?;
    }
    let from = r.1;
    let leds = r.short()?;
    r.take(leds * 4)?;
    (leds > 0).then(|| Lamp {
        id,
        leds,
        mode,
        before: sized(&body[from..r.1]),
    })
}

struct Link(TcpStream);

impl Link {
    fn open(port: u16) -> Result<Link, String> {
        let err = |e: std::io::Error| e.to_string();
        let wait = Duration::from_secs(3);
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let s = TcpStream::connect_timeout(&addr, wait).map_err(err)?;
        s.set_read_timeout(Some(wait)).map_err(err)?;
        s.set_write_timeout(Some(wait)).map_err(err)?;
        let _ = s.set_nodelay(true);
        let mut link = Link(s);
        link.send(0, NAME, b"Zenith\0")?;
        Ok(link)
    }

    fn send(&mut self, device: u32, what: u32, body: &[u8]) -> Result<(), String> {
        let mut p = b"ORGB".to_vec();
        for n in [device, what, body.len() as u32] {
            p.extend_from_slice(&n.to_le_bytes());
        }
        p.extend_from_slice(body);
        self.0.write_all(&p).map_err(|e| e.to_string())
    }

    fn ask(&mut self, device: u32, what: u32) -> Result<Vec<u8>, String> {
        self.send(device, what, &[])?;
        // serwer sam dosyła powiadomienia o zmianie urządzeń, więc odpowiedzią jest dopiero pakiet z tym numerem
        for _ in 0..16 {
            let mut h = [0u8; 16];
            self.0.read_exact(&mut h).map_err(|e| e.to_string())?;
            let n = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
            let len = n(12) as usize;
            if &h[..4] != b"ORGB" || len > MAX_BODY {
                return Err("corrupt packet".into());
            }
            let mut body = vec![0u8; len];
            self.0.read_exact(&mut body).map_err(|e| e.to_string())?;
            if n(8) == what {
                return Ok(body);
            }
        }
        Err("no answer".into())
    }

    fn lamps(&mut self) -> Result<Vec<Lamp>, String> {
        let b = self.ask(0, COUNT)?;
        let n = b.get(..4).and_then(|b| b.try_into().ok());
        let n = u32::from_le_bytes(n.ok_or("bad count")?);
        let mut out = Vec::new();
        for id in 0..n.min(MAX_DEVICES) {
            out.extend(lamp(id, &self.ask(id, DATA)?));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Vec<u8> {
        let mut b = (s.len() as u16 + 1).to_le_bytes().to_vec();
        b.extend_from_slice(s.as_bytes());
        b.push(0);
        b
    }

    fn device() -> Vec<u8> {
        let mut b = vec![0; 8];
        for s in ["Keyboard", "", "1.0", "", "HID"] {
            b.extend(text(s));
        }
        b.extend([2, 0, 1, 0, 0, 0]);
        for (name, n) in [("Direct", 0u16), ("Breathing", 1)] {
            b.extend(text(name));
            b.extend([7; 36]);
            b.extend(n.to_le_bytes());
            b.extend(vec![9; usize::from(n) * 4]);
        }
        b.extend([1, 0]);
        b.extend(text("Keys"));
        b.extend([0; 16]);
        b.extend([8, 0]);
        b.extend([0; 8]);
        b.extend([2, 0]);
        for s in ["A", "B"] {
            b.extend(text(s));
            b.extend([0; 4]);
        }
        b.extend([2, 0, 1, 2, 3, 0, 4, 5, 6, 0]);
        b
    }

    #[test]
    fn a_broken_device_never_panics() {
        crate::mangled::bytes(&[device()], |b| drop(lamp(0, b)));
    }

    #[test]
    fn reads_the_leds_and_how_to_put_them_back() {
        let l = lamp(3, &device()).unwrap();
        assert_eq!((l.id, l.leds), (3, 2));
        assert_eq!(l.before, colors(&[[1, 2, 3], [4, 5, 6]]));
        let mode = l.mode.unwrap();
        assert_eq!(
            mode.len(),
            u32::from_le_bytes(mode[..4].try_into().unwrap()) as usize
        );
        assert_eq!(mode[4..8], [1, 0, 0, 0]);
        assert!(mode.windows(9).any(|w| w == b"Breathing"));
        for cut in 0..device().len() {
            assert!(lamp(0, &device()[..cut]).is_none(), "{cut}");
        }
    }

    #[test]
    fn a_beat_flashes_and_fades() {
        let quiet = pulse(0.0, &[0; 48]);
        let beat = pulse(quiet, &[255; 48]);
        assert_eq!((quiet, beat), (0.25, 1.0));
        let after = pulse(beat, &[0; 48]);
        assert!(after < beat && after > 0.8);
    }

    #[test]
    fn talks_to_a_fake_server() {
        let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = srv.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let mut s = Link(srv.accept().unwrap().0);
            let read = |s: &mut Link| {
                let mut h = [0u8; 16];
                s.0.read_exact(&mut h).unwrap();
                let mut b = vec![0; h[12] as usize];
                s.0.read_exact(&mut b).unwrap();
                (u32::from_le_bytes(h[8..12].try_into().unwrap()), b)
            };
            assert_eq!(read(&mut s), (NAME, b"Zenith\0".to_vec()));
            assert_eq!(read(&mut s).0, COUNT);
            // powiadomienie o zmianie listy wpada przed odpowiedzią
            s.send(0, 100, &[]).unwrap();
            s.send(0, COUNT, &1u32.to_le_bytes()).unwrap();
            assert_eq!(read(&mut s).0, DATA);
            s.send(0, DATA, &device()).unwrap();
        });
        let lamps = Link::open(port).unwrap().lamps().unwrap();
        assert_eq!(lamps.len(), 1);
        t.join().unwrap();
    }
}
