//! Dźwięk, który gra komputer, jako mono 16 kHz; działa, dopóki `on` jest włączone.
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

#[cfg(windows)]
pub fn listen(heard: &Mutex<Vec<i16>>, on: &AtomicBool) -> Result<(), &'static str> {
    let com = wasapi::initialize_mta().is_ok();
    let result = capture(heard, on).map_err(|e| {
        crate::diag::warn(format!("[zenith] system audio capture failed: {e}"));
        "recBlocked"
    });
    if com {
        // SAFETY: initialize_mta udało się na tym wątku, a wszystkie obiekty COM z capture są już zwolnione
        unsafe { wasapi::deinitialize() };
    }
    result
}

/// Wszystkie programy oprócz Zenitha i jego procesów potomnych (Windows 10 2004 i nowsze).
#[cfg(windows)]
fn capture(heard: &Mutex<Vec<i16>>, on: &AtomicBool) -> Result<(), wasapi::WasapiError> {
    use std::sync::atomic::Ordering;
    use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};

    let format = WaveFormat::new(
        16,
        16,
        SampleType::Int,
        super::print::RATE as usize,
        1,
        None,
    );
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: 0,
    };
    let mut client = AudioClient::new_application_loopback_client(std::process::id(), false)?;
    client.initialize_client(&format, Direction::Capture, mode, None)?;
    let event = client.set_get_eventhandle()?;
    let packets = client.get_audiocaptureclient()?;
    client.start_stream()?;
    let mut bytes = std::collections::VecDeque::new();
    while on.load(Ordering::SeqCst) {
        // gdy nic nie gra, zdarzenia nie przychodzą, więc przekroczony czas to nie błąd
        let _ = event.wait_for_event(200);
        while packets.get_next_packet_size()?.unwrap_or(0) > 0 {
            packets.read_from_device_to_deque(&mut bytes)?;
        }
        push(heard, bytes.make_contiguous());
        bytes.clear();
    }
    client.stop_stream()
}

#[cfg(target_os = "linux")]
pub fn listen(heard: &Mutex<Vec<i16>>, on: &AtomicBool) -> Result<(), &'static str> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::sync::atomic::Ordering;

    // monitor wyjścia zbiera też Zenitha, więc rozpoznałby własny utwór
    let own = crate::native_audio::snapshot();
    if own.has_source && !own.paused {
        return Err("recOwn");
    }
    let rate = format!("--rate={}", super::print::RATE);
    let mut child = Command::new("parec")
        .args(["-d", "@DEFAULT_MONITOR@", "--format=s16le", "--channels=1"])
        .args([rate.as_str(), "--latency-msec=100"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "recNoParec")?;
    let Some(mut out) = child.stdout.take() else {
        return Err("recBlocked");
    };
    std::thread::scope(|s| {
        // uśpione wyjście nic nie wysyła, a odczyt czeka; przerywa go dopiero zabicie parec
        let reader = s.spawn(move || {
            let mut part = [0u8; 3200];
            while out.read_exact(&mut part).is_ok() {
                push(heard, &part);
            }
        });
        while on.load(Ordering::SeqCst) && !reader.is_finished() {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let _ = child.kill();
        let _ = child.wait();
    });
    match on.load(Ordering::SeqCst) {
        true => Err("recBlocked"),
        false => Ok(()),
    }
}

/// macOS nie daje dostępu do dźwięku innych programów bez osobnego sterownika, więc przycisku tam nie ma.
#[cfg(not(any(windows, target_os = "linux")))]
pub fn listen(_: &Mutex<Vec<i16>>, _: &AtomicBool) -> Result<(), &'static str> {
    Err("recBlocked")
}

#[cfg(any(windows, target_os = "linux"))]
fn push(heard: &Mutex<Vec<i16>>, bytes: &[u8]) {
    let samples = bytes.as_chunks().0.iter().map(|b| i16::from_le_bytes(*b));
    heard
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .extend(samples);
}
