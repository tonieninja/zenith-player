// osobny proces do teledysków powyżej 720p, oszczędza pamięć okna

use crate::video::{clock, play, Film, Format, Mf, Next, Part, Tick, CONTAIN, TOO_SLOW};
use std::cell::Cell;
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::mem::ManuallyDrop;
use std::net::TcpStream;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{implement, w, Interface, GUID, Ref, Result as Win, HRESULT, HSTRING};
use windows::Win32::Foundation::{
    DuplicateHandle, DUPLICATE_SAME_ACCESS, E_FAIL, E_NOTIMPL, HANDLE, HMODULE, RECT, S_OK,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D10::ID3D10Multithread;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN};
use zenith_player_lib as zp;

const FLAG: &str = "--video-card";
const TAG: &str = "\u{1}zv ";
const DRIFT: f64 = 0.008;
static SLOW: Mutex<Option<(Instant, f64)>> = Mutex::new(None);
const SLOW_FOR: Duration = Duration::from_secs(3600);
const HEAVY: f64 = 6e8;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) const NO_DECODER: &str = "no decoder: ";

struct Kid(Child);

impl Drop for Kid {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(crate) fn watch(
    url: &str,
    surface: isize,
    stop: &AtomicBool,
    real: &Arc<AtomicU32>,
    shown: impl Fn(i32, i32) + Send + 'static,
) -> Result<(), String> {
    let err = |e: io::Error| format!("card process: {e}");
    let trace = zp::child_dir("video").ok_or("card process: no folder")?;
    let _ = std::fs::remove_dir_all(&trace);
    let said = std::fs::create_dir_all(&trace).and_then(|()| std::fs::File::create(trace.join(zp::CHILD_SAID)));
    let child = Command::new(std::env::current_exe().map_err(err)?)
        .arg(FLAG)
        .arg(&trace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(said.map_or_else(|_| Stdio::null(), Stdio::from))
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(err)?;
    let mut kid = Kid(child);
    let (Some(mut to), Some(out)) = (kid.0.stdin.take(), kid.0.stdout.take()) else {
        return Err("card process: no pipes".into());
    };
    let mut theirs = HANDLE::default();
    // SAFETY: oba procesy żyją, a kopia uchwytu należy już do procesu z filmem i zniknie razem z nim
    let (wide, high) = unsafe {
        let from = HANDLE(surface as *mut _);
        DuplicateHandle(GetCurrentProcess(), from, HANDLE(kid.0.as_raw_handle()), &mut theirs, 0, false, DUPLICATE_SAME_ACCESS)
            .map_err(|e| format!("surface: {e}"))?;
        (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN))
    };
    let most = lock(&SLOW).filter(|(at, _)| at.elapsed() < SLOW_FOR).map_or(f64::MAX, |s| s.1);
    writeln!(to, "{} {wide} {high} {most} {url}", theirs.0 as isize).map_err(err)?;
    let real = real.clone();
    let said = std::thread::spawn(move || {
        let mut why = None;
        for line in BufReader::new(out).split(b'\n').map_while(Result::ok) {
            match String::from_utf8_lossy(&line).trim_end().strip_prefix(TAG).and_then(|l| l.split_once(' ')) {
                Some(("shown", size)) => {
                    if let Some((w, h)) = size.split_once(' ').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))) {
                        shown(w, h);
                    }
                }
                Some(("tall", h)) => real.store(h.parse().unwrap_or(0), Ordering::Relaxed),
                Some(("slow", load)) => {
                    if let Some(l) = load.parse().ok().filter(|l| *l > 0.0 && *l < most) {
                        *lock(&SLOW) = Some((Instant::now(), l));
                    }
                    why = Some(TOO_SLOW.to_string());
                }
                Some(("e", e)) => {
                    let what = e.strip_prefix(NO_DECODER).and_then(|w| w.split_once(' '));
                    let known = what.is_some_and(|(c, h)| !h.parse().is_ok_and(|h| zp::stream::no_decoder(c, h)));
                    why = Some(if known { format!("still {e}") } else { e.to_string() });
                }
                _ => {}
            }
        }
        why
    });
    let mut sent: Option<(Instant, Tick)> = None;
    while !stop.load(Ordering::Relaxed) {
        let now = clock();
        let same = sent.as_ref().is_some_and(|(at, was)| {
            (was.paused, was.rate) == (now.paused, now.rate) && (was.after(at.elapsed()).t - now.t).abs() < DRIFT
        });
        if !same {
            sent = Some((Instant::now(), now));
            let _ = writeln!(to, "{now}");
        }
        if said.is_finished() {
            let how = kid.0.wait().map_or_else(|e| e.to_string(), |s| s.to_string());
            let crash = zp::child_died(&trace, &how);
            let why = said.join().ok().flatten().or(crash);
            return Err(why.unwrap_or(format!("card process: {how}")));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

impl std::fmt::Display for Tick {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {} {}", self.t, self.paused, self.rate)
    }
}

impl Tick {
    fn read(line: &str) -> Option<Tick> {
        let mut p = line.split(' ');
        Some(Tick { t: p.next()?.parse().ok()?, paused: p.next()?.parse().ok()?, rate: p.next()?.parse().ok()? })
    }

    fn after(self, dt: Duration) -> Tick {
        let dt = if self.paused { 0.0 } else { dt.as_secs_f64() * self.rate };
        Tick { t: self.t + dt, ..self }
    }
}

struct Job {
    surface: isize,
    most: (u32, u32),
    limit: f64,
    url: String,
}

impl Job {
    fn read(line: &str) -> Option<Job> {
        let mut p = line.splitn(5, ' ');
        Some(Job {
            surface: p.next()?.parse().ok()?,
            most: (p.next()?.parse().ok()?, p.next()?.parse().ok()?),
            limit: p.next()?.parse().ok()?,
            url: p.next()?.to_string(),
        })
    }
}

fn say(what: std::fmt::Arguments) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{TAG}{what}").and_then(|()| out.flush());
}

pub fn run_child() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|a| a != FLAG) {
        return false;
    }
    zp::no_children();
    if let Some(dir) = args.next() {
        zp::init_child(dir.as_ref());
    }
    let (tx, first) = mpsc::channel();
    let ticks = Arc::new(Mutex::new((Instant::now(), Tick { t: 0.0, paused: true, rate: 1.0 })));
    let set = ticks.clone();
    std::thread::spawn(move || {
        let mut lines = io::stdin().lines().map_while(Result::ok);
        let mut job = lines.next().and_then(|l| Job::read(&l));
        for t in lines.filter_map(|l| Tick::read(&l)) {
            *lock(&set) = (Instant::now(), t);
            if let Some(job) = job.take() {
                let _ = tx.send(job);
            }
        }
        std::process::exit(0);
    });
    let Ok(job) = first.recv() else { return true };
    let now = move || {
        let (at, t) = *lock(&ticks);
        t.after(at.elapsed())
    };
    // SAFETY: COM i Media Foundation włączone na tym wątku, a proces kończy się razem z filmem
    let done = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        LoadLibraryW(w!("mfplat.dll"))
            .and_then(|_| MFStartup(MF_VERSION, MFSTARTUP_LITE))
            .map_err(at("media foundation"))
            .and_then(|()| film(&job, &now))
    };
    if let Err(e) = done {
        say(format_args!("e {e}"));
    }
    true
}

fn at(step: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("{step}: {e}")
}

unsafe fn film(job: &Job, now: &dyn Fn() -> Tick) -> Result<(), String> {
    // SAFETY: wszystkie obiekty żyją do końca tej funkcji, na wątku, który włączył MF
    unsafe {
        let net = Net::open(&job.url).map_err(|e| format!("net: {e}"))?;
        let (mut dev, mut ctx) = (None, None);
        let flags = D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            flags,
            None,
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
        .map_err(at("card"))?;
        let (Some(dev), Some(ctx)) = (dev, ctx) else { return Err("card: none".into()) };
        let mut film = Card {
            mf: open(&dev, &net)?,
            dev: dev.clone(),
            net: net.clone(),
            fresh: true,
            cold: true,
            drawn: Cell::new(0),
        };
        let secs = film.secs()?;
        net.widen(secs, START);
        slim();
        let load = film.mf.fmt.load;
        let slow = || {
            say(format_args!("slow {}", load * now().rate));
            Ok(())
        };
        if load * now().rate >= job.limit {
            return slow();
        }
        let (never, size) = (AtomicBool::new(false), AtomicU64::new(CONTAIN));
        let mut screen: Option<Screen> = None;
        play(&mut film, None, now, &never, &size, &never, |film: &Card, pic: &IMFSample, _| {
            let first = screen.is_none();
            let s = match &screen {
                Some(s) => s,
                None => screen.insert(Screen::new(&dev, &ctx, job, &film.mf.fmt).map_err(at("surface"))?),
            };
            s.draw(pic).map_err(at("draw"))?;
            if first {
                say(format_args!("shown {} {}", s.size.0, s.size.1));
            }
            let drawn = film.drawn.get() + 1;
            film.drawn.set(drawn);
            if drawn == 1 || drawn == 60 {
                slim();
            }
            if drawn == 60 {
                net.widen(secs, SPARE);
            }
            Ok(())
        })
        .or_else(|e| match e == TOO_SLOW {
            true if net.dry(secs) => Err("net: too slow".into()),
            true => slow(),
            false => Err(e),
        })
    }
}

fn slim() {
    // SAFETY: uchwyt własnego procesu jest zawsze ważny
    let _ = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}

unsafe fn reader(dev: &ID3D11Device, net: &Arc<Net>) -> Win<IMFSourceReader> {
    // SAFETY: jak w `film`
    unsafe {
        let _ = dev.cast::<ID3D10Multithread>()?.SetMultithreadProtected(true);
        let (mut token, mut manager, mut set) = (0, None, None);
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = manager.ok_or(E_FAIL)?;
        manager.ResetDevice(dev, token)?;
        let stream: IStream = Reading { net: net.clone(), at: Mutex::new(0) }.into();
        let bytes = MFCreateMFByteStreamOnStream(&stream)?;
        bytes.cast::<IMFAttributes>()?.SetString(&MF_BYTESTREAM_CONTENT_TYPE, &HSTRING::from(&net.mime))?;
        MFCreateAttributes(&mut set, 2)?;
        let set = set.ok_or(E_FAIL)?;
        set.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &manager)?;
        set.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        MFCreateSourceReaderFromByteStream(&bytes, &set)
    }
}

unsafe fn open(dev: &ID3D11Device, net: &Arc<Net>) -> Result<Mf, String> {
    // SAFETY: jak w `film`
    unsafe {
        let reader = reader(dev, net).map_err(at("open"))?;
        let kind = reader.GetNativeMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, 0);
        let kind = kind.and_then(|k| Ok((k.GetGUID(&MF_MT_SUBTYPE)?, k.GetUINT64(&MF_MT_FRAME_SIZE)?)));
        let mut codec = None;
        if let Ok((format, size)) = kind {
            say(format_args!("tall {}", size as u32));
            codec = CODECS.iter().find(|c| c.0 == format);
            if let Some((_, name, profile)) = codec.filter(|c| !decodes(dev, &c.2, size)) {
                let any = decodes(dev, profile, 1280 << 32 | 720);
                return Err(format!("{NO_DECODER}{name} {}", if any { size as u32 } else { 0 }));
            }
        }
        Mf::of(reader, &[MFVideoFormat_NV12, MFVideoFormat_P010]).map_err(|e| match codec {
            Some(c) if e.code() == MF_E_TOPO_CODEC_NOT_FOUND => format!("{NO_DECODER}{} 0", c.1),
            _ => at("format")(e),
        })
    }
}

const CODECS: [(GUID, &str, GUID); 2] = [
    (MFVideoFormat_VP90, "vp9", D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0),
    (MFVideoFormat_AV1, "av01", D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0),
];

fn decodes(dev: &ID3D11Device, profile: &GUID, size: u64) -> bool {
    let desc = D3D11_VIDEO_DECODER_DESC {
        Guid: *profile,
        SampleWidth: (size >> 32) as u32,
        SampleHeight: size as u32,
        OutputFormat: DXGI_FORMAT_NV12,
    };
    // SAFETY: urządzenie i opis żyją przez całe wywołanie
    dev.cast::<ID3D11VideoDevice>().and_then(|v| unsafe { v.GetVideoDecoderConfigCount(&desc) }).is_ok_and(|n| n > 0)
}

struct Card {
    mf: Mf,
    dev: ID3D11Device,
    net: Arc<Net>,
    fresh: bool,
    cold: bool,
    drawn: Cell<u32>,
}

impl Film for Card {
    type Pic = IMFSample;
    const PICKY: bool = true;
    fn next(&mut self) -> Result<Next<IMFSample>, String> {
        let next = self.mf.next()?;
        if matches!(next, Next::Pic(..)) && std::mem::take(&mut self.cold) {
            slim();
        }
        Ok(next)
    }
    fn seek(&mut self, t: f64) -> Result<(), String> {
        if !std::mem::take(&mut self.fresh) && self.net.mime.contains("webm") {
            // SAFETY: jak w `film`
            self.mf = unsafe { open(&self.dev, &self.net) }?;
            self.cold = true;
            self.drawn.set(0);
        }
        self.mf.seek(t)
    }
    fn secs(&mut self) -> Result<f64, String> {
        self.mf.secs()
    }
    fn heavy(&self) -> bool {
        self.mf.fmt.load > HEAVY
    }
    fn shown(&self) -> Part {
        self.mf.shown()
    }
}

struct Screen {
    vd: ID3D11VideoDevice,
    vc: ID3D11VideoContext1,
    kind: ID3D11VideoProcessorEnumerator,
    vp: ID3D11VideoProcessor,
    to: Option<ID3D11VideoProcessorOutputView>,
    chain: IDXGISwapChain1,
    size: (u32, u32),
}

fn inside((w, h): (u32, u32), most: (u32, u32)) -> (u32, u32) {
    let s = (most.0 as f64 / w as f64).min(most.1 as f64 / h as f64).min(1.0);
    let even = |v: u32| ((v as f64 * s).round() as u32 & !1).max(2);
    (even(w), even(h))
}

impl Screen {
    unsafe fn new(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, job: &Job, f: &Format) -> Win<Screen> {
        // SAFETY: urządzenie żyje dłużej niż `Screen`, a uchwyt powierzchni dał nam proces okna
        unsafe {
            let (vd, vc) = (dev.cast::<ID3D11VideoDevice>()?, ctx.cast::<ID3D11VideoContext1>()?);
            let (x, y, w, h) = f.shown;
            let size = inside((w as u32, h as u32), job.most);
            let rate = DXGI_RATIONAL { Numerator: 60, Denominator: 1 };
            let kind = vd.CreateVideoProcessorEnumerator(&D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: w as u32,
                InputHeight: h as u32,
                OutputFrameRate: rate,
                OutputWidth: size.0,
                OutputHeight: size.1,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            })?;
            let vp = vd.CreateVideoProcessor(&kind, 0)?;
            let from = RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 };
            vc.VideoProcessorSetStreamSourceRect(&vp, 0, true, Some(&from));
            vc.VideoProcessorSetStreamFrameFormat(&vp, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            vc.VideoProcessorSetStreamAutoProcessingMode(&vp, 0, false);
            vc.VideoProcessorSetStreamColorSpace1(&vp, 0, colors(f));
            vc.VideoProcessorSetOutputColorSpace1(&vp, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709);
            let factory: IDXGIFactoryMedia = dev.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
            let chain = factory.CreateSwapChainForCompositionSurfaceHandle(
                dev,
                Some(HANDLE(job.surface as *mut _)),
                &DXGI_SWAP_CHAIN_DESC1 {
                    Width: size.0,
                    Height: size.1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 3,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                    AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                    ..Default::default()
                },
                None,
            )?;
            let (back, mut to) = (chain.GetBuffer::<ID3D11Texture2D>(0)?, None);
            let view = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: Default::default(),
            };
            vd.CreateVideoProcessorOutputView(&back, &kind, &view, Some(&mut to))?;
            Ok(Screen { vd, vc, kind, vp, to, chain, size })
        }
    }

    unsafe fn draw(&self, pic: &IMFSample) -> Win<()> {
        // SAFETY: próbka trzyma teksturę do końca rysowania, a widok wejścia znika zaraz po nim
        unsafe {
            let buf = pic.GetBufferByIndex(0)?.cast::<IMFDXGIBuffer>()?;
            let mut tex: Option<ID3D11Texture2D> = None;
            buf.GetResource(&ID3D11Texture2D::IID, (&raw mut tex).cast())?;
            let view = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: buf.GetSubresourceIndex()? },
                },
            };
            let (tex, to, mut from) = (tex.ok_or(E_FAIL)?, self.to.as_ref().ok_or(E_FAIL)?, None);
            self.vd.CreateVideoProcessorInputView(&tex, &self.kind, &view, Some(&mut from))?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(from),
                ..Default::default()
            };
            let done = self.vc.VideoProcessorBlt(&self.vp, to, 0, std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            done?;
            match self.chain.Present(1, DXGI_PRESENT_DO_NOT_WAIT) {
                DXGI_ERROR_WAS_STILL_DRAWING => Ok(()),
                r => r.ok(),
            }
        }
    }
}

fn colors(f: &Format) -> DXGI_COLOR_SPACE_TYPE {
    match f.transfer {
        t if t == MFVideoTransFunc_2084.0 as u32 => DXGI_COLOR_SPACE_YCBCR_STUDIO_G2084_LEFT_P2020,
        t if t == MFVideoTransFunc_HLG.0 as u32 => DXGI_COLOR_SPACE_YCBCR_STUDIO_GHLG_TOPLEFT_P2020,
        _ if f.hd => DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
        _ => DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601,
    }
}

const BLOCK: usize = 256 << 10;
const HEAD: u64 = 1 << 20;
const LEAST: usize = 4 << 20;
const MOST: usize = 40 << 20;
const START: f64 = 1.5;
const SPARE: f64 = 6.0;
const NEAR: u64 = 1 << 20;
const SILENCE: Duration = Duration::from_secs(12);

struct Net {
    host: String,
    path: String,
    mime: String,
    front: Vec<u8>,
    head: Vec<u8>,
    total: u64,
    ahead: Mutex<Ahead>,
    moved: Condvar,
}

#[derive(Default)]
struct Ahead {
    from: u64,
    blocks: VecDeque<Vec<u8>>,
    held: usize,
    room: usize,
    want: u64,
    turn: u32,
    broken: Option<String>,
}

struct Reply {
    body: io::Take<BufReader<TcpStream>>,
    total: u64,
    mime: String,
}

fn get(host: &str, path: &str, from: u64, to: Option<u64>) -> io::Result<Reply> {
    let mut s = TcpStream::connect(host)?;
    s.set_read_timeout(Some(Duration::from_secs(20)))?;
    let to = to.map(|t| t.to_string()).unwrap_or_default();
    write!(s, "GET {path} HTTP/1.1\r\nHost: {host}\r\nRange: bytes={from}-{to}\r\nConnection: close\r\n\r\n")?;
    let mut r = BufReader::new(s);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let status = line.split(' ').nth(1).unwrap_or("").to_string();
    if status != "206" {
        return Err(io::Error::other(format!("status {status}")));
    }
    let (mut len, mut total, mut mime) = (None, None, String::new());
    loop {
        line.clear();
        if r.read_line(&mut line)? <= 2 {
            break;
        }
        let Some((k, v)) = line.trim_end().split_once(':') else { continue };
        match k.to_ascii_lowercase().as_str() {
            "content-length" => len = v.trim().parse::<u64>().ok(),
            "content-range" => total = v.rsplit('/').next().and_then(|t| t.trim().parse::<u64>().ok()),
            "content-type" => mime = v.trim().to_string(),
            _ => {}
        }
    }
    let (Some(len), Some(total)) = (len, total) else { return Err(io::Error::other("no length")) };
    Ok(Reply { body: r.take(len), total, mime })
}

impl Net {
    fn open(url: &str) -> io::Result<Arc<Net>> {
        let (host, path) = url
            .strip_prefix("http://")
            .and_then(|u| u.split_at_checked(u.find('/')?))
            .ok_or_else(|| io::Error::other("address"))?;
        let mut first = get(host, path, 0, Some(HEAD - 1))?;
        let mut head = Vec::with_capacity(HEAD as usize);
        first.body.read_to_end(&mut head)?;
        let read = |from: u64, n: u64| {
            if let Some(b) = head.get(from as usize..(from + n) as usize) {
                return Ok(b.to_vec());
            }
            let mut b = Vec::new();
            get(host, path, from, Some(from + n - 1))?.body.read_to_end(&mut b)?;
            Ok(b)
        };
        let front = match first.mime.contains("mp4") {
            true => zp::mp4_front(&head, first.total, read)?.unwrap_or_default(),
            false => Vec::new(),
        };
        let net = Arc::new(Net {
            host: host.into(),
            path: path.into(),
            mime: first.mime,
            front,
            total: first.total,
            ahead: Mutex::new(Ahead { from: head.len() as u64, room: LEAST, ..Default::default() }),
            moved: Condvar::new(),
            head,
        });
        let pull = net.clone();
        std::thread::spawn(move || pull.pull());
        Ok(net)
    }

    fn rate(&self, secs: f64) -> f64 {
        self.total as f64 / secs.max(1.0)
    }

    fn widen(&self, secs: f64, spare: f64) {
        lock(&self.ahead).room = ((self.rate(secs) * spare) as usize).clamp(LEAST, MOST);
        self.moved.notify_all();
    }

    fn dry(&self, secs: f64) -> bool {
        let a = lock(&self.ahead);
        let end = a.from + a.held as u64;
        end < self.total && end < a.want + (self.rate(secs) / 2.0) as u64
    }

    fn len(&self) -> u64 {
        self.front.len() as u64 + self.total
    }

    fn room(&self, turn: Option<u32>) -> Option<(u32, u64)> {
        let mut a = lock(&self.ahead);
        loop {
            if turn.is_some_and(|t| t != a.turn) {
                return None;
            }
            let end = a.from + a.held as u64;
            if a.want > 0 && end < self.total && (a.held < a.room || end < a.want) && a.broken.is_none() {
                return Some((a.turn, end));
            }
            a = self.moved.wait(a).unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn pull(&self) {
        let mut tries = 0;
        loop {
            let Some((turn, at)) = self.room(None) else { continue };
            let got = get(&self.host, &self.path, at, None).and_then(|r| match r.total == self.total {
                true => self.keep(turn, r.body, &mut tries),
                false => Err(io::Error::other("another file")),
            });
            let Err(e) = got else { continue };
            tries += 1;
            if tries > 4 {
                lock(&self.ahead).broken = Some(e.to_string());
                self.moved.notify_all();
                tries = 0;
                continue;
            }
            std::thread::sleep(Duration::from_millis(150 << tries));
        }
    }

    fn keep(&self, turn: u32, mut body: impl Read, tries: &mut u32) -> io::Result<()> {
        loop {
            let mut b = Vec::with_capacity(BLOCK);
            body.by_ref().take(BLOCK as u64).read_to_end(&mut b)?;
            if b.is_empty() {
                let a = lock(&self.ahead);
                return match a.turn != turn || a.from + a.held as u64 >= self.total {
                    true => Ok(()),
                    false => Err(io::ErrorKind::UnexpectedEof.into()),
                };
            }
            *tries = 0;
            {
                let mut a = lock(&self.ahead);
                if a.turn != turn {
                    return Ok(());
                }
                a.held += b.len();
                a.blocks.push_back(b);
            }
            self.moved.notify_all();
            if self.room(Some(turn)).is_none() {
                return Ok(());
            }
        }
    }

    fn copy(&self, at: u64, out: &mut [u8]) -> io::Result<()> {
        if let Some(b) = self.head.get(at as usize..at as usize + out.len()) {
            out.copy_from_slice(b);
            return Ok(());
        }
        let end = at + out.len() as u64;
        let mut a = lock(&self.ahead);
        if at < a.from || at > a.from + a.held as u64 + NEAR {
            let turn = a.turn.wrapping_add(1);
            *a = Ahead { from: at, room: a.room, turn, ..Default::default() };
        }
        a.want = end;
        self.moved.notify_all();
        while a.from + (a.held as u64) < end {
            if let Some(e) = a.broken.take() {
                return Err(io::Error::other(e));
            }
            let (next, late) = self.moved.wait_timeout(a, SILENCE).unwrap_or_else(PoisonError::into_inner);
            if late.timed_out() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            a = next;
        }
        while a.blocks.front().is_some_and(|b| a.from + b.len() as u64 <= at) {
            let old = a.blocks.pop_front().map_or(0, |b| b.len());
            a.from += old as u64;
            a.held -= old;
        }
        let (mut skip, mut left) = ((at - a.from) as usize, out);
        for b in &a.blocks {
            let part = b.get(skip..).unwrap_or(&[]);
            let n = part.len().min(left.len());
            left[..n].copy_from_slice(&part[..n]);
            left = &mut left[n..];
            skip = skip.saturating_sub(b.len());
            if left.is_empty() {
                break;
            }
        }
        drop(a);
        self.moved.notify_all();
        Ok(())
    }

    fn read(&self, at: u64, out: &mut [u8]) -> io::Result<usize> {
        let n = (out.len() as u64).min(self.len().saturating_sub(at)) as usize;
        let front = self.front.get(at as usize..).unwrap_or(&[]);
        let k = front.len().min(n);
        out[..k].copy_from_slice(&front[..k]);
        if k < n {
            self.copy(at + k as u64 - self.front.len() as u64, &mut out[k..n])?;
        }
        Ok(n)
    }
}

#[implement(IStream)]
struct Reading {
    net: Arc<Net>,
    at: Mutex<u64>,
}

impl ISequentialStream_Impl for Reading_Impl {
    fn Read(&self, to: *mut core::ffi::c_void, n: u32, got: *mut u32) -> HRESULT {
        let mut at = lock(&self.at);
        // SAFETY: Media Foundation daje bufor na `n` bajtów i miejsce na ich liczbę, chyba że to null
        let out = unsafe { std::slice::from_raw_parts_mut(to.cast::<u8>(), n as usize) };
        let Ok(done) = self.net.read(*at, out) else { return E_FAIL };
        *at += done as u64;
        if !got.is_null() {
            // SAFETY: jak wyżej
            unsafe { *got = done as u32 };
        }
        S_OK
    }

    fn Write(&self, _: *const core::ffi::c_void, _: u32, _: *mut u32) -> HRESULT {
        E_NOTIMPL
    }
}

impl IStream_Impl for Reading_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, now: *mut u64) -> Win<()> {
        let mut at = lock(&self.at);
        let base = match from {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => *at,
            _ => self.net.len(),
        };
        *at = base.checked_add_signed(by).ok_or(E_FAIL)?;
        if !now.is_null() {
            // SAFETY: wskaźnik wywołującego, sprawdzony wyżej
            unsafe { *now = *at };
        }
        Ok(())
    }

    fn Stat(&self, to: *mut STATSTG, _: &STATFLAG) -> Win<()> {
        // SAFETY: miejsce na wynik daje wywołujący
        unsafe {
            *to = STATSTG { r#type: STGTY_STREAM.0 as u32, cbSize: self.net.len(), grfMode: STGM_READ, ..Default::default() }
        };
        Ok(())
    }

    fn SetSize(&self, _: u64) -> Win<()> {
        Err(E_NOTIMPL.into())
    }

    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Win<()> {
        Err(E_NOTIMPL.into())
    }

    fn Commit(&self, _: &STGC) -> Win<()> {
        Ok(())
    }

    fn Revert(&self) -> Win<()> {
        Ok(())
    }

    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Win<()> {
        Err(E_NOTIMPL.into())
    }

    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Win<()> {
        Err(E_NOTIMPL.into())
    }

    fn Clone(&self) -> Win<IStream> {
        Err(E_NOTIMPL.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn serve(file: Vec<u8>, cut: usize) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/film", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for s in l.incoming().map_while(Result::ok) {
                let file = file.clone();
                std::thread::spawn(move || {
                    let mut r = BufReader::new(s);
                    let (mut line, mut range) = (String::new(), String::new());
                    while r.read_line(&mut line).is_ok_and(|n| n > 2) {
                        if let Some(v) = line.strip_prefix("Range: bytes=") {
                            range = v.trim().to_string();
                        }
                        line.clear();
                    }
                    let (a, b) = range.split_once('-').unwrap();
                    let a: usize = a.parse().unwrap();
                    let b = b.parse().map_or(file.len(), |b: usize| (b + 1).min(file.len()));
                    let mut s = r.into_inner();
                    let _ = write!(
                        s,
                        "HTTP/1.1 206 Partial Content\r\ncontent-type: video/webm\r\nContent-Length: {}\r\nContent-Range: bytes {a}-{}/{}\r\n\r\n",
                        b - a,
                        b - 1,
                        file.len()
                    );
                    let _ = s.write_all(&file[a..b.min(a.saturating_add(cut))]);
                });
            }
        });
        url
    }

    #[test]
    fn a_film_from_the_net_reads_like_a_file() {
        let file: Vec<u8> = (0..7_000_003u32).map(|i| (i ^ i >> 9) as u8).collect();
        for cut in [usize::MAX, 1_500_001] {
            let net = Net::open(&serve(file.clone(), cut)).unwrap();
            assert_eq!((net.len(), net.mime.as_str()), (file.len() as u64, "video/webm"));
            let check = |at: usize, n: usize| {
                let mut b = vec![0; n];
                let got = net.read(at as u64, &mut b).unwrap();
                assert_eq!(got, n.min(file.len() - at));
                assert!(b[..got] == file[at..at + got], "{at}+{n}");
            };
            (0..12).for_each(|i| check(i * 200_000, 200_000));
            check(2_300_000, 300_000);
            check(6_000_000, 10);
            check(1_000_000, 5_000_000);
            check(6_900_000, 262_144);
            check(100, 5000);
            net.widen(1.0, SPARE);
            check(3_000_000, 4_000_003);
        }
    }

    #[test]
    fn an_empty_reserve_blames_the_net_and_not_the_card() {
        let dry = |held: usize, total: u64| {
            let ahead = Mutex::new(Ahead { from: 500, held, want: 600, ..Default::default() });
            let (host, path, mime) = Default::default();
            Net { host, path, mime, front: vec![], head: vec![], total, ahead, moved: Condvar::new() }.dry(512.0)
        };
        assert!(dry(200_000, 1 << 30));
        assert!(!dry(3 << 20, 1 << 30));
        assert!(!dry(200_000, 200_500), "the whole film is already here");
    }

    #[test]
    fn a_refusal_ends_the_film_instead_of_hanging_it() {
        let gone = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}/film", l.local_addr().unwrap())
        };
        assert!(Net::open(&gone).is_err());
        assert!(Net::open("ftp://a/b").is_err());
    }

    #[test]
    fn the_picture_is_never_bigger_than_the_film_or_the_screen() {
        assert_eq!(inside((3840, 2160), (1920, 1080)), (1920, 1080));
        assert_eq!(inside((1920, 1080), (3840, 2160)), (1920, 1080));
        assert_eq!(inside((7680, 3240), (1920, 1080)), (1920, 810));
        assert_eq!(inside((3840, 2160), (3840, 1080)), (1920, 1080));
        assert_eq!(inside((2160, 3840), (1920, 1080)), (608, 1080));
    }

    #[test]
    fn the_clock_runs_between_corrections_and_stands_on_pause() {
        let t = Tick::read(&Tick { t: 12.5, paused: false, rate: 1.5 }.to_string()).unwrap();
        assert_eq!(t.after(Duration::from_secs(2)).t, 15.5);
        let p = Tick { paused: true, ..t };
        assert_eq!(p.after(Duration::from_secs(2)).t, 12.5);
        assert!(Tick::read("12.5 maybe 1").is_none());
        let job = Job::read("1234 1920 1080 2e9 http://127.0.0.1:1/a b").unwrap();
        assert_eq!((job.surface, job.most, job.limit), (1234, (1920, 1080), 2e9));
        assert_eq!(job.url, "http://127.0.0.1:1/a b");
    }
}
