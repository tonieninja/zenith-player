//! Efekty VST3 na wyjściu, z oknami samych wtyczek.
// tylko Windows; na Linuksie okno wtyczki potrzebuje pętli X11, na macOS NSView

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{Class, ComPtr, ComWrapper, Interface};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const SCAN: &str = "--vst-scan";
pub const PREF: &str = "zenith_vst";
pub const MAX: usize = 4;
const BLOCK: usize = 1024;
const QUEUES: usize = 64;

/// Wtyczka znaleziona na dysku; jeden plik może nieść ich kilkadziesiąt.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Found {
    pub path: String,
    pub cid: String,
    pub name: String,
    #[serde(default)]
    pub vendor: String,
}

/// Wtyczka w łańcuchu razem ze swoimi ustawieniami.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Saved {
    #[serde(flatten)]
    pub what: Found,
    pub on: bool,
    #[serde(default)]
    pub state: [String; 2],
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn ok(r: tresult) -> bool {
    r == kResultOk
}

fn text(s: &[c_char]) -> String {
    let b: Vec<u8> = s
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    String::from_utf8_lossy(&b).trim().to_string()
}

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain([0]).collect()
}

fn hex(id: &TUID) -> String {
    id.iter().map(|b| format!("{:02x}", *b as u8)).collect()
}

fn unhex(s: &str) -> Option<TUID> {
    let mut id = [0; 16];
    if s.len() != 32 || !s.is_ascii() {
        return None;
    }
    for (i, b) in id.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()? as c_char;
    }
    Some(id)
}

fn module(path: &Path) -> PathBuf {
    let inside = match std::env::consts::ARCH {
        "aarch64" => "arm64-win",
        "x86" => "x86-win",
        _ => "x86_64-win",
    };
    match path.is_dir() {
        true => path
            .join("Contents")
            .join(inside)
            .join(path.file_name().unwrap_or_default()),
        false => path.to_path_buf(),
    }
}

/// Biblioteka zostaje w pamięci do końca programu: wtyczki rzadko znoszą zwolnienie i ponowne wczytanie.
fn factory(path: &Path) -> Result<ComPtr<IPluginFactory>, String> {
    let file = wide(module(path).as_os_str());
    // SAFETY: ścieżka kończy się zerem; wskaźniki funkcji mają podpisy z opisu VST3 i żyją tak długo jak biblioteka
    unsafe {
        let dirs = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS;
        let lib = LoadLibraryExW(file.as_ptr(), std::ptr::null_mut(), dirs);
        if lib.is_null() {
            return Err(format!("not loaded: {}", std::io::Error::last_os_error()));
        }
        if let Some(init) = GetProcAddress(lib, c"InitDll".as_ptr().cast()) {
            let init: extern "system" fn() -> bool = std::mem::transmute(init);
            if !init() {
                return Err("InitDll failed".into());
            }
        }
        let get =
            GetProcAddress(lib, c"GetPluginFactory".as_ptr().cast()).ok_or("not a VST3 plugin")?;
        let get: extern "system" fn() -> *mut IPluginFactory = std::mem::transmute(get);
        ComPtr::from_raw(get()).ok_or("no factory".into())
    }
}

fn classes(path: &Path) -> Result<Vec<Found>, String> {
    let f = factory(path)?;
    let f2 = f.cast::<IPluginFactory2>();
    let mut out = Vec::new();
    // SAFETY: struktury są zwykłymi danymi C, a fabryka wypełnia je przed powrotem
    unsafe {
        for i in 0..f.countClasses() {
            let mut a: PClassInfo = std::mem::zeroed();
            if !ok(f.getClassInfo(i, &mut a)) || text(&a.category) != "Audio Module Class" {
                continue;
            }
            let mut b: PClassInfo2 = std::mem::zeroed();
            let more = f2.as_ref().is_some_and(|f| ok(f.getClassInfo2(i, &mut b)));
            let kinds = if more {
                text(&b.subCategories)
            } else {
                String::new()
            };
            if kinds.contains("Instrument") {
                continue;
            }
            out.push(Found {
                path: path.to_string_lossy().into_owned(),
                cid: hex(&a.cid),
                name: text(&a.name),
                vendor: if more { text(&b.vendor) } else { String::new() },
            });
        }
    }
    Ok(out)
}

/// Proces, który tylko wypisuje wtyczki z jednego pliku: awaria cudzej biblioteki nie zamyka odtwarzacza.
pub fn run_scan() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(SCAN.as_ref()) {
        return false;
    }
    // SAFETY: tylko ustawia sposób zgłaszania błędów w tym procesie, bez okien systemu
    unsafe {
        windows_sys::Win32::System::Diagnostics::Debug::SetErrorMode(0x8003);
    }
    if let Some(got) = args.next().and_then(|p| classes(Path::new(&p)).ok()) {
        println!("{}", serde_json::to_string(&got).unwrap_or_default());
    }
    true
}

fn files() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut dirs: Vec<PathBuf> = env("CommonProgramFiles")
        .map(|d| d.join("VST3"))
        .into_iter()
        .collect();
    dirs.extend(env("LOCALAPPDATA").map(|d| d.join("Programs/Common/VST3")));
    let mut out = Vec::new();
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("vst3"))
            {
                out.push(p);
            } else if p.is_dir() {
                dirs.push(p);
            }
        }
    }
    out.sort();
    out
}

fn ask(path: &Path) -> Option<Vec<Found>> {
    use std::os::windows::process::CommandExt;
    let mut child = std::process::Command::new(std::env::current_exe().ok()?)
        .arg(SCAN)
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .creation_flags(0x0800_0000)
        .spawn()
        .ok()?;
    let out = child.stdout.take()?;
    let read = std::thread::spawn(move || std::io::read_to_string(out).ok());
    let start = Instant::now();
    while child.try_wait().ok()?.is_none() {
        // wtyczka, która czeka na okno z licencją, nie zatrzyma szukania
        if start.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.wait();
    // własne napisy wtyczki idą na to samo wyjście, więc liczy się ostatni wiersz
    serde_json::from_str(read.join().ok()??.lines().last()?).ok()
}

/// Wszystkie efekty z dysku; pierwsze szukanie trwa kilka sekund, więc poza wątkiem okna.
pub fn scan() -> Vec<Found> {
    let mut all: Vec<Found> = files().iter().filter_map(|p| ask(p)).flatten().collect();
    all.sort_by_key(|f| (f.vendor.to_lowercase(), f.name.to_lowercase()));
    all
}

struct Host;

impl Class for Host {
    type Interfaces = (IHostApplication,);
}

fn guid<I: Interface>() -> [c_char; 16] {
    I::IID.map(|b| b as c_char)
}

impl IHostApplicationTrait for Host {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        // SAFETY: wtyczka podaje bufor na 128 znaków
        let name = unsafe { &mut *name };
        name.fill(0);
        for (to, c) in name.iter_mut().zip("Zenith".encode_utf16()) {
            *to = c as _;
        }
        kResultOk
    }

    unsafe fn createInstance(
        &self,
        cid: *mut TUID,
        _: *mut TUID,
        obj: *mut *mut c_void,
    ) -> tresult {
        // SAFETY: oba wskaźniki podaje wtyczka zgodnie z opisem VST3; licznik odwołań przechodzi na nią
        unsafe {
            let made = match *cid {
                c if c == guid::<IMessage>() => ComWrapper::new(Message::default())
                    .to_com_ptr::<IMessage>()
                    .map(|p| p.into_raw().cast()),
                c if c == guid::<IAttributeList>() => ComWrapper::new(Attrs::default())
                    .to_com_ptr::<IAttributeList>()
                    .map(|p| p.into_raw().cast()),
                _ => None,
            };
            *obj = made.unwrap_or(std::ptr::null_mut());
            if made.is_some() {
                kResultOk
            } else {
                kNoInterface
            }
        }
    }
}

struct Message {
    id: RefCell<CString>,
    attrs: ComPtr<IAttributeList>,
}

impl Default for Message {
    fn default() -> Self {
        let attrs = ComWrapper::new(Attrs::default());
        Message {
            id: RefCell::default(),
            attrs: attrs.to_com_ptr().expect("Attrs implements IAttributeList"),
        }
    }
}

impl Class for Message {
    type Interfaces = (IMessage,);
}

impl IMessageTrait for Message {
    unsafe fn getMessageID(&self) -> FIDString {
        self.id.borrow().as_ptr()
    }

    unsafe fn setMessageID(&self, id: FIDString) {
        if !id.is_null() {
            // SAFETY: napis C od wtyczki, kopiowany od razu
            *self.id.borrow_mut() = unsafe { CStr::from_ptr(id) }.to_owned();
        }
    }

    unsafe fn getAttributes(&self) -> *mut IAttributeList {
        self.attrs.as_ptr()
    }
}

enum Attr {
    Int(i64),
    Float(f64),
    Text(Vec<TChar>),
    Bytes(Box<[u8]>),
}

#[derive(Default)]
struct Attrs(RefCell<HashMap<CString, Attr>>);

impl Attrs {
    // SAFETY: `id` to napis C od wtyczki, żywy przez całe wywołanie
    unsafe fn put(&self, id: *const c_char, v: Attr) -> tresult {
        if id.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: jak wyżej
        let key = unsafe { CStr::from_ptr(id) }.to_owned();
        self.0.borrow_mut().insert(key, v);
        kResultOk
    }

    unsafe fn with(&self, id: *const c_char, f: impl FnOnce(&Attr) -> bool) -> tresult {
        if id.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: jak w `put`
        let key = unsafe { CStr::from_ptr(id) };
        if self.0.borrow().get(key).is_some_and(f) {
            kResultOk
        } else {
            kResultFalse
        }
    }
}

impl Class for Attrs {
    type Interfaces = (IAttributeList,);
}

// SAFETY dla całego bloku: wskaźniki pochodzą od wtyczki i są ważne przez czas wywołania, jak wymaga VST3
#[allow(clippy::undocumented_unsafe_blocks)]
impl IAttributeListTrait for Attrs {
    unsafe fn setInt(&self, id: *const c_char, value: int64) -> tresult {
        unsafe { self.put(id, Attr::Int(value)) }
    }

    unsafe fn getInt(&self, id: *const c_char, value: *mut int64) -> tresult {
        unsafe { self.with(id, |a| matches!(a, Attr::Int(v) if { *value = *v; true })) }
    }

    unsafe fn setFloat(&self, id: *const c_char, value: f64) -> tresult {
        unsafe { self.put(id, Attr::Float(value)) }
    }

    unsafe fn getFloat(&self, id: *const c_char, value: *mut f64) -> tresult {
        unsafe { self.with(id, |a| matches!(a, Attr::Float(v) if { *value = *v; true })) }
    }

    unsafe fn setString(&self, id: *const c_char, string: *const TChar) -> tresult {
        unsafe {
            let mut v = Vec::new();
            while *string.add(v.len()) != 0 {
                v.push(*string.add(v.len()));
            }
            self.put(id, Attr::Text(v))
        }
    }

    unsafe fn getString(&self, id: *const c_char, string: *mut TChar, size: uint32) -> tresult {
        unsafe {
            self.with(id, |a| {
                let Attr::Text(v) = a else { return false };
                let room = size as usize / size_of::<TChar>();
                let n = v.len().min(room.saturating_sub(1));
                std::ptr::copy_nonoverlapping(v.as_ptr(), string, n);
                if room > 0 {
                    *string.add(n) = 0;
                }
                true
            })
        }
    }

    unsafe fn setBinary(&self, id: *const c_char, data: *const c_void, size: uint32) -> tresult {
        unsafe {
            let bytes = if data.is_null() {
                &[]
            } else {
                std::slice::from_raw_parts(data.cast::<u8>(), size as usize)
            };
            self.put(id, Attr::Bytes(bytes.into()))
        }
    }

    unsafe fn getBinary(
        &self,
        id: *const c_char,
        data: *mut *const c_void,
        size: *mut uint32,
    ) -> tresult {
        unsafe {
            self.with(id, |a| {
                let Attr::Bytes(v) = a else { return false };
                *data = v.as_ptr().cast();
                *size = v.len() as u32;
                true
            })
        }
    }
}

/// Ustawienia wtyczki w pamięci.
#[derive(Default)]
struct Stream {
    data: RefCell<Vec<u8>>,
    at: Cell<usize>,
}

impl Class for Stream {
    type Interfaces = (IBStream,);
}

// SAFETY dla całego bloku: bufory i liczniki podaje wtyczka, a `n` nie przekracza ich rozmiaru
#[allow(clippy::undocumented_unsafe_blocks)]
impl IBStreamTrait for Stream {
    unsafe fn read(&self, buffer: *mut c_void, num: int32, got: *mut int32) -> tresult {
        let data = self.data.borrow();
        let from = self.at.get().min(data.len());
        let n = (num.max(0) as usize).min(data.len() - from);
        unsafe {
            std::ptr::copy_nonoverlapping(data[from..].as_ptr(), buffer.cast(), n);
            if !got.is_null() {
                *got = n as i32;
            }
        }
        self.at.set(from + n);
        kResultOk
    }

    unsafe fn write(&self, buffer: *mut c_void, num: int32, put: *mut int32) -> tresult {
        let n = num.max(0) as usize;
        let from = self.at.get();
        if from + n > 32 << 20 {
            return kResultFalse;
        }
        let mut data = self.data.borrow_mut();
        if data.len() < from + n {
            data.resize(from + n, 0);
        }
        unsafe {
            std::ptr::copy_nonoverlapping(buffer.cast::<u8>(), data[from..].as_mut_ptr(), n);
            if !put.is_null() {
                *put = n as i32;
            }
        }
        self.at.set(from + n);
        kResultOk
    }

    unsafe fn seek(&self, pos: int64, mode: int32, result: *mut int64) -> tresult {
        let base = match mode {
            1 => self.at.get() as i64,
            2 => self.data.borrow().len() as i64,
            _ => 0,
        };
        let to = base.saturating_add(pos).clamp(0, 32 << 20);
        self.at.set(to as usize);
        if !result.is_null() {
            unsafe { *result = to };
        }
        kResultOk
    }

    unsafe fn tell(&self, pos: *mut int64) -> tresult {
        unsafe { *pos = self.at.get() as i64 };
        kResultOk
    }
}

fn stream_of(b64: &str) -> Option<ComWrapper<Stream>> {
    let data = B64.decode(b64).ok().filter(|d| !d.is_empty())?;
    Some(ComWrapper::new(Stream {
        data: RefCell::new(data),
        at: Cell::new(0),
    }))
}

fn written(put: impl FnOnce(*mut IBStream) -> tresult) -> String {
    let s = ComWrapper::new(Stream::default());
    let p = s
        .to_com_ptr::<IBStream>()
        .expect("Stream implements IBStream");
    put(p.as_ptr());
    let data = s.data.borrow();
    B64.encode(&*data)
}

/// Jedna zmiana parametru na blok; stałe miejsce, bo wątek dźwięku nie przydziela pamięci.
#[derive(Default)]
struct Queue {
    id: Cell<u32>,
    value: Cell<f64>,
}

impl Class for Queue {
    type Interfaces = (IParamValueQueue,);
}

impl IParamValueQueueTrait for Queue {
    unsafe fn getParameterId(&self) -> ParamID {
        self.id.get()
    }

    unsafe fn getPointCount(&self) -> int32 {
        1
    }

    unsafe fn getPoint(&self, _: int32, offset: *mut int32, value: *mut ParamValue) -> tresult {
        // SAFETY: miejsca na wynik podaje wtyczka
        unsafe {
            *offset = 0;
            *value = self.value.get();
        }
        kResultOk
    }

    unsafe fn addPoint(&self, _: int32, value: ParamValue, index: *mut int32) -> tresult {
        self.value.set(value);
        if !index.is_null() {
            // SAFETY: jak wyżej
            unsafe { *index = 0 };
        }
        kResultOk
    }
}

struct Changes {
    n: Cell<usize>,
    queues: Vec<(ComWrapper<Queue>, ComPtr<IParamValueQueue>)>,
}

impl Changes {
    fn new() -> ComWrapper<Changes> {
        let one = |_| {
            let q = ComWrapper::new(Queue::default());
            let p = q.to_com_ptr().expect("Queue implements IParamValueQueue");
            (q, p)
        };
        ComWrapper::new(Changes {
            n: Cell::new(0),
            queues: (0..QUEUES).map(one).collect(),
        })
    }

    fn slot(&self, id: u32) -> Option<usize> {
        let n = self.n.get();
        let i = self.queues[..n]
            .iter()
            .position(|q| q.0.id.get() == id)
            .unwrap_or(n);
        if i == n {
            self.queues.get(n)?.0.id.set(id);
            self.n.set(n + 1);
        }
        Some(i)
    }
}

impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}

impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> int32 {
        self.n.get() as i32
    }

    unsafe fn getParameterData(&self, index: int32) -> *mut IParamValueQueue {
        let live = &self.queues[..self.n.get()];
        live.get(index as usize)
            .map_or(std::ptr::null_mut(), |q| q.1.as_ptr())
    }

    unsafe fn addParameterData(
        &self,
        id: *const ParamID,
        index: *mut int32,
    ) -> *mut IParamValueQueue {
        // SAFETY: `id` i `index` podaje wtyczka
        let Some(i) = self.slot(unsafe { *id }) else {
            return std::ptr::null_mut();
        };
        if !index.is_null() {
            // SAFETY: jak wyżej
            unsafe { *index = i as i32 };
        }
        self.queues[i].1.as_ptr()
    }
}

/// Ruch gałki w oknie wtyczki: do wątku dźwięku i do zapisu ustawień.
struct Handler {
    moved: Arc<Mutex<Vec<(u32, f64)>>>,
    dirty: Arc<AtomicBool>,
}

impl Class for Handler {
    type Interfaces = (IComponentHandler,);
}

impl IComponentHandlerTrait for Handler {
    unsafe fn beginEdit(&self, _: ParamID) -> tresult {
        kResultOk
    }

    unsafe fn performEdit(&self, id: ParamID, value: ParamValue) -> tresult {
        let mut m = lock(&self.moved);
        match m.iter_mut().find(|p| p.0 == id) {
            Some(p) => p.1 = value,
            None => m.push((id, value)),
        }
        self.dirty.store(true, Ordering::Relaxed);
        kResultOk
    }

    unsafe fn endEdit(&self, _: ParamID) -> tresult {
        kResultOk
    }

    unsafe fn restartComponent(&self, _: int32) -> tresult {
        self.dirty.store(true, Ordering::Relaxed);
        kResultOk
    }
}

struct Frame(Cell<HWND>);

impl Class for Frame {
    type Interfaces = (IPlugFrame,);
}

impl IPlugFrameTrait for Frame {
    unsafe fn resizeView(&self, view: *mut IPlugView, size: *mut ViewRect) -> tresult {
        // SAFETY: prostokąt i widok podaje wtyczka, a okno żyje, dopóki widok jest do niego przypięty
        unsafe {
            fit(self.0.get(), &*size);
            if let Some(v) = vst3::ComRef::from_raw(view) {
                v.onSize(size);
            }
        }
        kResultOk
    }
}

struct Work {
    input: [Box<[f32; BLOCK]>; 2],
    output: [Box<[f32; BLOCK]>; 2],
    at: i64,
}

/// To, czego potrzebuje wątek dźwięku od jednej wtyczki.
struct Tap {
    processor: ComPtr<IAudioProcessor>,
    changes: ComWrapper<Changes>,
    meters: ComWrapper<Changes>,
    moved: Arc<Mutex<Vec<(u32, f64)>>>,
    shown: Mutex<Vec<(u32, f64)>>,
    rate: AtomicU32,
    // trzymane przez cały blok: przy zmianie wyjścia przez chwilę żyją dwa strumienie
    work: Mutex<Work>,
}

// SAFETY: obiektów wtyczki dotyka tylko ten, kto trzyma `work`, a zmiany konfiguracji idą poza łańcuchem
unsafe impl Send for Tap {}
// SAFETY: jak wyżej
unsafe impl Sync for Tap {}

impl Tap {
    /// Najwyżej `BLOCK` ramek stereo w miejscu.
    fn run(&self, out: &mut [f32]) {
        let n = out.len() / 2;
        let Ok(mut w) = self.work.try_lock() else {
            return;
        };
        let w = &mut *w;
        for (i, f) in out.as_chunks::<2>().0.iter().enumerate() {
            (w.input[0][i], w.input[1][i]) = (f[0], f[1]);
        }
        self.changes.n.set(0);
        self.meters.n.set(0);
        if let Ok(mut m) = self.moved.try_lock() {
            for (id, v) in m.drain(..) {
                if let Some(i) = self.changes.slot(id) {
                    self.changes.queues[i].0.value.set(v);
                }
            }
        }
        let mut ins = [w.input[0].as_mut_ptr(), w.input[1].as_mut_ptr()];
        let mut outs = [w.output[0].as_mut_ptr(), w.output[1].as_mut_ptr()];
        let bus = |b: &mut [*mut f32]| AudioBusBuffers {
            numChannels: b.len() as i32,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: b.as_mut_ptr(),
            },
        };
        let (mut a, mut b) = (bus(&mut ins), bus(&mut outs));
        // SAFETY: ProcessContext i ProcessData to zwykłe dane C, a bufory mają co najmniej `n` próbek
        let done = unsafe {
            let mut ctx: ProcessContext = std::mem::zeroed();
            ctx.state = (ProcessContext_::StatesAndFlags_::kPlaying
                | ProcessContext_::StatesAndFlags_::kTempoValid) as u32;
            (ctx.sampleRate, ctx.tempo, ctx.projectTimeSamples) =
                (self.rate.load(Ordering::Relaxed) as f64, 120.0, w.at);
            let mut d: ProcessData = std::mem::zeroed();
            d.symbolicSampleSize = SymbolicSampleSizes_::kSample32;
            (d.numSamples, d.numInputs, d.numOutputs) = (n as i32, 1, 1);
            (d.inputs, d.outputs, d.processContext) = (&mut a, &mut b, &mut ctx);
            d.inputParameterChanges = self
                .changes
                .as_com_ref()
                .map_or(std::ptr::null_mut(), |c| c.as_ptr());
            d.outputParameterChanges = self
                .meters
                .as_com_ref()
                .map_or(std::ptr::null_mut(), |c| c.as_ptr());
            ok(self.processor.process(&mut d))
        };
        w.at += n as i64;
        if done {
            for (i, f) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let (l, r) = (w.output[0][i], w.output[1][i]);
                // wtyczka, która odda NaN, uciszyłaby limiter na dobre
                (f[0], f[1]) = if l.is_finite() && r.is_finite() {
                    (l, r)
                } else {
                    (0.0, 0.0)
                };
            }
        }
        if let (true, Ok(mut s)) = (self.meters.n.get() > 0, self.shown.try_lock()) {
            s.clear();
            s.extend(
                self.meters.queues[..self.meters.n.get()]
                    .iter()
                    .map(|q| (q.0.id.get(), q.0.value.get())),
            );
        }
    }
}

static CHAIN: Mutex<Vec<Arc<Tap>>> = Mutex::new(Vec::new());
static VERSION: AtomicU64 = AtomicU64::new(0);
static SEEN: AtomicU64 = AtomicU64::new(0);
static LIVE: AtomicBool = AtomicBool::new(false);
static RATE: AtomicU32 = AtomicU32::new(48_000);

/// Czy jakaś wtyczka zmienia teraz dźwięk.
pub fn live() -> bool {
    LIVE.load(Ordering::Relaxed)
}

/// Łańcuch po stronie strumienia wyjściowego.
// opóźnienie wtyczek nie przesuwa tekstu piosenki; dodać do zegara, gdy ktoś użyje fazy liniowej
#[derive(Default)]
pub struct Rack {
    version: u64,
    taps: Vec<Arc<Tap>>,
    rate: u32,
}

impl Rack {
    pub fn new(rate: u32) -> Self {
        RATE.store(rate, Ordering::Relaxed);
        // także w trakcie wczytywania: wtyczka otwarta dla poprzedniej częstotliwości milczałaby bez błędu
        if TO.get().is_some() {
            post(Cmd::Rate);
        }
        Rack {
            rate,
            taps: Vec::with_capacity(MAX),
            ..Default::default()
        }
    }

    pub fn process(&mut self, out: &mut [f32]) {
        let v = VERSION.load(Ordering::Acquire);
        if v != self.version {
            // stary łańcuch może być już zwalniany, więc w razie zajętej blokady blok idzie bez efektów
            let Ok(c) = CHAIN.try_lock() else {
                return;
            };
            self.taps.clear();
            self.taps.extend(
                c.iter()
                    .filter(|t| t.rate.load(Ordering::Relaxed) == self.rate)
                    .cloned(),
            );
            self.version = v;
            SEEN.store(v, Ordering::Release);
        }
        for t in &self.taps {
            for part in out.chunks_mut(BLOCK * 2) {
                t.run(part);
            }
        }
    }
}

/// Oddaje dopiero wtedy, gdy wątek dźwięku gra już nowym łańcuchem albo stoi.
fn publish(taps: Vec<Arc<Tap>>) {
    LIVE.store(!taps.is_empty(), Ordering::Relaxed);
    // poprzednie zwalnia ten wątek, a nie wątek dźwięku
    let old = std::mem::replace(&mut *lock(&CHAIN), taps);
    let v = VERSION.fetch_add(1, Ordering::AcqRel) + 1;
    let start = Instant::now();
    while SEEN.load(Ordering::Acquire) < v && start.elapsed() < Duration::from_millis(200) {
        std::thread::sleep(Duration::from_millis(2));
    }
    drop(old);
}

// wątek wtyczek: tworzenie, okna i zapis; wtyczki wymagają, żeby to był zawsze ten sam wątek z pętlą okien

struct Plugin {
    saved: Saved,
    component: ComPtr<IComponent>,
    controller: Option<ComPtr<IEditController>>,
    // kontroler bywa tym samym obiektem co komponent i wtedy kończy się razem z nim
    apart: bool,
    links: Option<[ComPtr<IConnectionPoint>; 2]>,
    tap: Arc<Tap>,
    dirty: Arc<AtomicBool>,
    window: Option<(HWND, ComPtr<IPlugView>, ComWrapper<Frame>)>,
    _host: ComPtr<IHostApplication>,
    _handler: ComWrapper<Handler>,
}

impl Plugin {
    fn open(saved: Saved, rate: u32) -> Result<Plugin, String> {
        let f = factory(Path::new(&saved.what.path))?;
        let cid = unhex(&saved.what.cid).ok_or("bad id")?;
        let host = ComWrapper::new(Host)
            .to_com_ptr::<IHostApplication>()
            .ok_or("host")?;
        let ctx: *mut FUnknown = host.as_ptr().cast();
        // SAFETY: kolejność i wątek jak w opisie VST3; każdy wskaźnik z fabryki przejmuje ComPtr
        unsafe {
            let make = |cid: &TUID, iid: [c_char; 16]| -> Option<*mut c_void> {
                let mut p = std::ptr::null_mut();
                ok(f.createInstance(cid.as_ptr(), iid.as_ptr(), &mut p))
                    .then_some(p)
                    .filter(|p| !p.is_null())
            };
            let component = make(&cid, guid::<IComponent>()).ok_or("not created")?;
            let component =
                ComPtr::from_raw(component.cast::<IComponent>()).ok_or("not created")?;
            if !ok(component.initialize(ctx)) {
                return Err("not initialized".into());
            }
            let processor = component.cast::<IAudioProcessor>().ok_or("no audio")?;
            let same = component.cast::<IEditController>();
            let apart = same.is_none();
            let controller = same.or_else(|| {
                let mut id: TUID = [0; 16];
                ok(component.getControllerClassId(&mut id)).then_some(())?;
                let c = ComPtr::from_raw(
                    make(&id, guid::<IEditController>())?.cast::<IEditController>(),
                )?;
                ok(c.initialize(ctx)).then_some(c)
            });
            let moved = Arc::new(Mutex::new(Vec::with_capacity(QUEUES)));
            let dirty = Arc::new(AtomicBool::new(false));
            let handler = ComWrapper::new(Handler {
                moved: moved.clone(),
                dirty: dirty.clone(),
            });
            let mut links = None;
            if let Some(c) = &controller {
                if let Some(h) = handler.as_com_ref::<IComponentHandler>() {
                    c.setComponentHandler(h.as_ptr());
                }
                if let (true, Some(a), Some(b)) = (
                    apart,
                    component.cast::<IConnectionPoint>(),
                    c.cast::<IConnectionPoint>(),
                ) {
                    a.connect(b.as_ptr());
                    b.connect(a.as_ptr());
                    links = Some([a, b]);
                }
            }
            restore(&component, controller.as_ref(), &saved.state);
            let (mut i, mut o) = (SpeakerArr::kStereo, SpeakerArr::kStereo);
            processor.setBusArrangements(&mut i, 1, &mut o, 1);
            let audio = MediaTypes_::kAudio;
            for dir in [BusDirections_::kInput, BusDirections_::kOutput] {
                if component.getBusCount(audio, dir) < 1 {
                    return Err("not an effect".into());
                }
                let mut arr = 0;
                if ok(processor.getBusArrangement(dir, 0, &mut arr)) && arr.count_ones() != 2 {
                    return Err("not stereo".into());
                }
                component.activateBus(audio, dir, 0, 1);
            }
            let tap = Tap {
                processor,
                changes: Changes::new(),
                meters: Changes::new(),
                moved,
                shown: Mutex::new(Vec::with_capacity(QUEUES)),
                rate: AtomicU32::new(0),
                work: Mutex::new(Work {
                    input: [Box::new([0.0; BLOCK]), Box::new([0.0; BLOCK])],
                    output: [Box::new([0.0; BLOCK]), Box::new([0.0; BLOCK])],
                    at: 0,
                }),
            };
            start(&component, &tap, rate)?;
            Ok(Plugin {
                saved,
                component,
                controller,
                apart,
                links,
                tap: Arc::new(tap),
                dirty,
                window: None,
                _host: host,
                _handler: handler,
            })
        }
    }

    fn state(&self) -> [String; 2] {
        // SAFETY: strumień żyje przez całe wywołanie, a wątek jest ten sam, który stworzył wtyczkę
        unsafe {
            [
                written(|s| self.component.getState(s)),
                self.controller
                    .as_ref()
                    .map_or(String::new(), |c| written(|s| c.getState(s))),
            ]
        }
    }

    fn show(&mut self) {
        if let Some((w, ..)) = &self.window {
            // SAFETY: okno tego wątku
            unsafe {
                ShowWindow(*w, SW_RESTORE);
                SetForegroundWindow(*w);
            }
            return;
        }
        let Some(c) = &self.controller else { return };
        // SAFETY: widok przejmuje ComPtr, a okno powstaje i ginie na tym wątku
        unsafe {
            let Some(view) = ComPtr::from_raw(c.createView(ViewType::kEditor)) else {
                return;
            };
            if !ok(view.isPlatformTypeSupported(kPlatformTypeHWND)) {
                return;
            }
            let resize = ok(view.canResize());
            let style = WS_CAPTION
                | WS_SYSMENU
                | WS_MINIMIZEBOX
                | if resize {
                    WS_THICKFRAME | WS_MAXIMIZEBOX
                } else {
                    0
                };
            let title = wide(self.saved.what.name.as_ref());
            let inst = GetModuleHandleW(std::ptr::null());
            let w = CreateWindowExW(
                0,
                class(),
                title.as_ptr(),
                style | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                640,
                480,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                inst,
                std::ptr::null(),
            );
            if w.is_null() {
                return;
            }
            let frame = ComWrapper::new(Frame(Cell::new(w)));
            if let Some(f) = frame.as_com_ref::<IPlugFrame>() {
                view.setFrame(f.as_ptr());
            }
            if let Some(s) = view.cast::<IPlugViewContentScaleSupport>() {
                s.setContentScaleFactor(
                    windows_sys::Win32::UI::HiDpi::GetDpiForWindow(w) as f32 / 96.0,
                );
            }
            let mut size: ViewRect = std::mem::zeroed();
            if ok(view.getSize(&mut size)) {
                fit(w, &size);
            }
            if !ok(view.attached(w.cast(), kPlatformTypeHWND)) {
                view.setFrame(std::ptr::null_mut());
                DestroyWindow(w);
                return;
            }
            // `as _`: 32-bitowy Windows bierze tu i32
            SetWindowLongPtrW(w, GWLP_USERDATA, view.as_ptr() as _);
            ShowWindow(w, SW_SHOW);
            SetForegroundWindow(w);
            self.window = Some((w, view, frame));
        }
    }

    fn hide(&mut self) {
        if let Some((w, view, _frame)) = self.window.take() {
            // SAFETY: najpierw wtyczka odpina się od okna, potem okno znika
            unsafe {
                SetWindowLongPtrW(w, GWLP_USERDATA, 0);
                view.setFrame(std::ptr::null_mut());
                view.removed();
                DestroyWindow(w);
            }
        }
    }

    fn close(mut self) {
        self.hide();
        // SAFETY: wątek dźwięku oddał już tę wtyczkę (`publish`), więc nikt inny jej nie woła
        unsafe {
            self.tap.processor.setProcessing(0);
            self.component.setActive(0);
            if let Some([a, b]) = self.links.take() {
                a.disconnect(b.as_ptr());
                b.disconnect(a.as_ptr());
            }
            if let Some(c) = self.controller.take() {
                c.setComponentHandler(std::ptr::null_mut());
                if self.apart {
                    c.terminate();
                }
            }
            self.component.terminate();
        }
    }
}

// SAFETY: wołane z wątku wtyczek, gdy wątek dźwięku nie gra tą wtyczką
unsafe fn start(component: &ComPtr<IComponent>, tap: &Tap, rate: u32) -> Result<(), String> {
    // SAFETY: jak wyżej
    unsafe {
        let mut s: ProcessSetup = std::mem::zeroed();
        (s.symbolicSampleSize, s.maxSamplesPerBlock, s.sampleRate) =
            (SymbolicSampleSizes_::kSample32, BLOCK as i32, rate as f64);
        if !ok(tap.processor.setupProcessing(&mut s)) {
            return Err("sample rate refused".into());
        }
        component.setActive(1);
        tap.processor.setProcessing(1);
    }
    tap.rate.store(rate, Ordering::Relaxed);
    // pierwsze bloki przydzielają pamięć i trwają nawet 5 ms, więc idą tutaj, a nie w wątku dźwięku
    for _ in 0..8 {
        tap.run(&mut [0.0; BLOCK * 2]);
    }
    Ok(())
}

// SAFETY: wołane z wątku, który stworzył oba obiekty
unsafe fn restore(
    component: &ComPtr<IComponent>,
    controller: Option<&ComPtr<IEditController>>,
    state: &[String; 2],
) {
    let ptr = |s: &ComWrapper<Stream>| {
        s.as_com_ref::<IBStream>()
            .map_or(std::ptr::null_mut(), |r| r.as_ptr())
    };
    // SAFETY: strumienie żyją przez czas wywołań
    unsafe {
        if let Some(s) = stream_of(&state[0]) {
            component.setState(ptr(&s));
        }
        let Some(c) = controller else { return };
        // nowa wtyczka też mówi kontrolerowi, od czego zaczyna
        if let Some(s) = stream_of(&written(|s| component.getState(s))) {
            c.setComponentState(ptr(&s));
        }
        if let Some(s) = stream_of(&state[1]) {
            c.setState(ptr(&s));
        }
    }
}

fn class() -> *const u16 {
    static NAME: OnceLock<Vec<u16>> = OnceLock::new();
    NAME.get_or_init(|| {
        let name = wide("ZenithVst".as_ref());
        // SAFETY: nazwa żyje do końca programu
        unsafe {
            let inst = GetModuleHandleW(std::ptr::null());
            let mut c: WNDCLASSW = std::mem::zeroed();
            c.lpfnWndProc = Some(proc);
            c.hInstance = inst;
            c.lpszClassName = name.as_ptr();
            c.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
            c.hIcon = LoadIconW(inst, std::ptr::without_provenance(1));
            RegisterClassW(&c);
        }
        name
    })
    .as_ptr()
}

/// Okno o wnętrzu dokładnie takim, jakiego chce wtyczka.
fn fit(w: HWND, size: &ViewRect) {
    // SAFETY: okno tego wątku, a `r` jest zwykłą strukturą na stosie
    unsafe {
        let mut r = RECT {
            left: 0,
            top: 0,
            right: size.right - size.left,
            bottom: size.bottom - size.top,
        };
        let style = GetWindowLongPtrW(w, GWL_STYLE) as u32;
        windows_sys::Win32::UI::HiDpi::AdjustWindowRectExForDpi(
            &mut r,
            style,
            0,
            0,
            windows_sys::Win32::UI::HiDpi::GetDpiForWindow(w),
        );
        let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        SetWindowPos(
            w,
            std::ptr::null_mut(),
            0,
            0,
            r.right - r.left,
            r.bottom - r.top,
            flags,
        );
    }
}

unsafe extern "system" fn proc(w: HWND, msg: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    // SAFETY: GWLP_USERDATA to widok przypięty do tego okna albo zero
    unsafe {
        let view = GetWindowLongPtrW(w, GWLP_USERDATA) as *mut IPlugView;
        match msg {
            WM_CLOSE => {
                post(Cmd::Hide(w as usize));
                0
            }
            WM_SIZE if a as u32 != SIZE_MINIMIZED => {
                if let Some(v) = vst3::ComRef::from_raw(view) {
                    let (x, y) = ((b & 0xffff) as i32, (b >> 16 & 0xffff) as i32);
                    let mut now: ViewRect = std::mem::zeroed();
                    if !ok(v.getSize(&mut now))
                        || (now.right - now.left, now.bottom - now.top) != (x, y)
                    {
                        v.onSize(&mut ViewRect {
                            left: 0,
                            top: 0,
                            right: x,
                            bottom: y,
                        });
                    }
                }
                0
            }
            _ => DefWindowProcW(w, msg, a, b),
        }
    }
}

enum Cmd {
    Set(Vec<Saved>, bool),
    Show(usize),
    Hide(usize),
    Rate,
    Quit(Sender<()>),
}

static TO: OnceLock<(Mutex<Sender<Cmd>>, AtomicU32)> = OnceLock::new();
static NOW: Mutex<Vec<(Saved, Option<String>)>> = Mutex::new(Vec::new());

fn post(cmd: Cmd) {
    let (tx, thread) = TO.get_or_init(|| {
        let (tx, rx) = channel();
        let (up, id) = channel();
        let _ = std::thread::Builder::new()
            .name("zenith-vst".into())
            .spawn(move || {
                // SAFETY: tylko pyta system o numer tego wątku
                let _ =
                    up.send(unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() });
                serve(rx);
            });
        (Mutex::new(tx), AtomicU32::new(id.recv().unwrap_or(0)))
    });
    let _ = lock(tx).send(cmd);
    // SAFETY: pusty komunikat, który tylko budzi pętlę
    unsafe { PostThreadMessageW(thread.load(Ordering::Relaxed), WM_APP, 0, 0) };
}

fn serve(rx: Receiver<Cmd>) {
    // SAFETY: pętla okien tego wątku; OLE potrzebują okna wtyczek do przeciągania
    unsafe {
        windows_sys::Win32::System::Ole::OleInitialize(std::ptr::null());
        let mut m: MSG = std::mem::zeroed();
        PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        let mut all: Vec<Plugin> = Vec::new();
        let mut timer = 0;
        loop {
            while let Ok(cmd) = rx.try_recv() {
                if !handle(cmd, &mut all) {
                    return;
                }
            }
            // bez otwartego okna wątek śpi; przy otwartym odświeża mierniki i pilnuje zapisu
            let open = all.iter().any(|p| p.window.is_some());
            if open && timer == 0 {
                timer = SetTimer(std::ptr::null_mut(), 0, 33, None);
            } else if !open && timer != 0 {
                KillTimer(std::ptr::null_mut(), timer);
                timer = 0;
            }
            if GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) <= 0 {
                return;
            }
            if m.message == WM_TIMER && m.hwnd.is_null() && m.wParam == timer {
                meters(&all);
                continue;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

fn meters(all: &[Plugin]) {
    for p in all.iter().filter(|p| p.window.is_some()) {
        let shown = std::mem::take(&mut *lock(&p.tap.shown));
        for (id, v) in shown {
            if let Some(c) = &p.controller {
                // SAFETY: kontroler tego wątku
                unsafe { c.setParamNormalized(id, v) };
            }
        }
    }
}

/// `false` kończy wątek.
fn handle(cmd: Cmd, all: &mut Vec<Plugin>) -> bool {
    match cmd {
        Cmd::Set(want, write) => {
            let mut old: Vec<Option<Plugin>> = all.drain(..).map(Some).collect();
            let mut rows = Vec::new();
            for s in want.into_iter().take(MAX) {
                let had = old
                    .iter_mut()
                    .find(|p| p.as_ref().is_some_and(|p| p.saved.what == s.what))
                    .and_then(Option::take);
                if !s.on {
                    let state = had.as_ref().map_or(s.state.clone(), Plugin::state);
                    old.extend(had.map(Some));
                    rows.push((Saved { state, ..s }, None));
                    continue;
                }
                match had.map_or_else(|| Plugin::open(s.clone(), RATE.load(Ordering::Relaxed)), Ok)
                {
                    Ok(p) => {
                        rows.push((
                            Saved {
                                state: p.state(),
                                ..s
                            },
                            None,
                        ));
                        all.push(p);
                    }
                    Err(e) => {
                        crate::diag::warn(format!("[vst] {}: {e}", s.what.name));
                        rows.push((s, Some(e)));
                    }
                }
            }
            publish(all.iter().map(|p| p.tap.clone()).collect());
            old.into_iter().flatten().for_each(Plugin::close);
            *lock(&NOW) = rows;
            if write {
                save();
            }
            crate::host::emit("zenith-vst", serde_json::Value::Null);
        }
        Cmd::Show(i) => {
            let what = lock(&NOW).get(i).map(|r| r.0.what.clone());
            if let Some(p) = all
                .iter_mut()
                .find(|p| Some(&p.saved.what) == what.as_ref())
            {
                p.show();
            }
        }
        Cmd::Hide(w) => {
            if let Some(p) = all
                .iter_mut()
                .find(|p| p.window.as_ref().is_some_and(|x| x.0 as usize == w))
            {
                p.hide();
                keep(all);
            }
        }
        Cmd::Rate => {
            let rate = RATE.load(Ordering::Relaxed);
            if all
                .iter()
                .all(|p| p.tap.rate.load(Ordering::Relaxed) == rate)
            {
                return true;
            }
            publish(Vec::new());
            for p in all.iter() {
                // SAFETY: łańcuch jest pusty, więc wątek dźwięku nie gra tą wtyczką
                let ready = unsafe {
                    p.tap.processor.setProcessing(0);
                    p.component.setActive(0);
                    start(&p.component, &p.tap, rate)
                };
                if let Err(e) = ready {
                    crate::diag::warn(format!("[vst] {}: {e}", p.saved.what.name));
                }
            }
            publish(all.iter().map(|p| p.tap.clone()).collect());
        }
        Cmd::Quit(done) => {
            keep(all);
            publish(Vec::new());
            all.drain(..).for_each(Plugin::close);
            let _ = done.send(());
            return false;
        }
    }
    true
}

/// Ustawienia zmienione w oknach wtyczek trafiają na dysk.
fn keep(all: &[Plugin]) {
    let mut any = false;
    for p in all
        .iter()
        .filter(|p| p.dirty.swap(false, Ordering::Relaxed))
    {
        if let Some(row) = lock(&NOW).iter_mut().find(|r| r.0.what == p.saved.what) {
            row.0.state = p.state();
            any = true;
        }
    }
    if any {
        save();
    }
}

fn save() {
    let rows: Vec<Saved> = lock(&NOW).iter().map(|r| r.0.clone()).collect();
    crate::prefs::put(PREF, &serde_json::to_string(&rows).unwrap_or_default());
}

/// Łańcuch z ustawień; w trybie awaryjnym zostaje pusty, bo to cudzy kod w naszym procesie.
pub fn init() {
    let saved = crate::prefs::value(PREF).and_then(|v| serde_json::from_str::<Vec<Saved>>(&v).ok());
    let Some(saved) = saved.filter(|s| !s.is_empty()) else {
        return;
    };
    let why = crate::safe_mode::on().then(|| "safe mode".to_string());
    // lista od razu, bo wtyczka dodana w trakcie wczytywania zapisałaby się zamiast całego łańcucha
    *lock(&NOW) = saved.iter().map(|s| (s.clone(), why.clone())).collect();
    if why.is_none() {
        post(Cmd::Set(saved, false));
    }
}

/// Wtyczki w łańcuchu i błąd każdej, której nie udało się uruchomić.
pub fn chain() -> Vec<(Saved, Option<String>)> {
    lock(&NOW).clone()
}

pub fn set(rows: Vec<Saved>) {
    post(Cmd::Set(rows, true));
}

pub fn show(i: usize) {
    post(Cmd::Show(i));
}

/// Przy wyjściu z programu: ustawienia z otwartych okien, najwyżej 2 s.
pub fn quit() {
    if TO.get().is_some() {
        let (tx, rx) = channel();
        post(Cmd::Quit(tx));
        let _ = rx.recv_timeout(Duration::from_secs(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_survive_the_settings_file() {
        let id: TUID = std::array::from_fn(|i| (i as i16 * 17 - 128) as c_char);
        assert_eq!(unhex(&hex(&id)), Some(id));
        assert!(unhex("zz").is_none() && unhex(&"ż".repeat(16)).is_none());
    }

    #[test]
    fn a_stream_reads_back_what_was_written() {
        let raw = written(|s| {
            // SAFETY: strumień z `written` i bufor na stosie
            unsafe {
                let s = vst3::ComRef::from_raw(s).unwrap();
                let mut n = 0;
                assert!(ok(s.write(b"abcd".as_ptr() as *mut c_void, 4, &mut n)));
                assert!(ok(s.seek(1, 0, std::ptr::null_mut())));
                s.write(b"X".as_ptr() as *mut c_void, 1, &mut n)
            }
        });
        assert_eq!(B64.decode(raw).unwrap(), b"aXcd");
        assert!(stream_of("").is_none());
    }

    #[test]
    fn one_block_carries_the_last_value_of_each_parameter() {
        let c = Changes::new();
        for (id, v) in [(7, 0.1), (9, 0.5), (7, 0.9)] {
            let i = c.slot(id).unwrap();
            c.queues[i].0.value.set(v);
        }
        assert_eq!(c.n.get(), 2);
        assert_eq!(c.queues[0].0.value.get(), 0.9);
        assert!(
            (0..QUEUES as u32 + 9)
                .filter_map(|i| c.slot(100 + i))
                .count()
                == QUEUES - 2
        );
    }
}
