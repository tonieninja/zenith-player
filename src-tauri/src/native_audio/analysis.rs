use super::*;

pub(super) static WAVES: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());

/// Koniec słyszalnej muzyki: `fade` szuka wygaszenia pod crossfade, `trim` długiego cichego ogona.
pub async fn tail_end(url: String, d: f64, fade: bool, trim: bool) -> Option<f64> {
    if url.is_empty() || !d.is_finite() || d < 30.0 {
        return None;
    }
    with_buf(url, move |buf| {
        decode::audible_end(buf, d, fade, trim).ok().flatten()
    })
    .await
}

// grający albo przygotowany plik leży już w spoolu decku; osobne pobieranie dublowało ruch
pub(super) fn shared_buf(url: &str) -> Option<Arc<source::Buf>> {
    let e = engine()?;
    let st = e.st.lock().unwrap_or_else(|p| p.into_inner());
    st.decks
        .iter()
        .find(|deck| deck.holds(url))
        .and_then(|deck| deck.buf.clone())
        .filter(|b| b.healthy())
}

pub(super) async fn with_buf<R: Send + 'static>(
    url: String,
    f: impl FnOnce(Arc<source::Buf>) -> Option<R> + Send + 'static,
) -> Option<R> {
    let shared = shared_buf(&url);
    crate::rt::spawn_blocking(move || {
        let own = shared.is_none();
        let buf = shared.unwrap_or_else(|| source::open(&url));
        let r = f(buf.clone());
        if own {
            buf.cancel();
        }
        r
    })
    .await
    .ok()
    .flatten()
}

#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct Feel {
    pub bpm: Option<f64>,
    pub genre: Option<String>,
}

/// Tempo i gatunek utworu na życzenie; każdy liczy się raz, potem czyta z bazy.
pub async fn feel(
    id: &str,
    duration: f64,
    tempo: bool,
    genre: Option<(&str, &str)>,
) -> Result<Feel, String> {
    let mut known = crate::db::with(|c| crate::db::feel_get(c, id))?;
    if tempo && !known.analyzed {
        engine().filter(|e| e.live).ok_or("no engine")?;
        let url = crate::stream::get_stream_url(id.to_string(), None)
            .await?
            .ok_or("no stream")?;
        // minuta od 30. sekundy omija intro; krótki utwór idzie od początku
        let from = if duration > 100.0 { 30.0 } else { 0.0 };
        let t = with_buf(url, move |buf| decode::tempo(buf, from, 60.0).ok())
            .await
            .ok_or("decode")?;
        let id = id.to_string();
        known.bpm = t.map(|t| t.bpm);
        crate::db::with(move |c| {
            crate::db::feel_put_tempo(c, &id, t.map(|t| t.bpm), t.map(|t| t.beat))
        })?;
    }
    if let (Some((artist, title)), None) = (genre, &known.genre) {
        let g = crate::link_import::deezer_genre(artist, title)
            .await?
            .unwrap_or_default();
        let (id, g2) = (id.to_string(), g.clone());
        crate::db::with(move |c| crate::db::feel_put_genre(c, &id, &g2))?;
        known.genre = Some(g);
    }
    Ok(Feel {
        bpm: known.bpm,
        genre: known.genre.filter(|g| !g.is_empty()),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Nerd {
    pub(super) codec: Option<&'static str>,
    pub(super) sample_rate: Option<u32>,
    pub(super) channels: Option<usize>,
    pub(super) output_rate: u32,
    pub(super) output_bits: u32,
    pub(super) output_float: bool,
    pub(super) exclusive: bool,
    pub(super) bit_perfect: bool,
    pub(super) bitrate_kbps: Option<u32>,
    pub(super) mime: String,
    pub(super) buffered_secs: f64,
    pub(super) downloaded_pct: Option<f64>,
    pub(super) latency_ms: f64,
    pub(super) underruns: u32,
}

// średnia z rozmiaru pliku i długości: kontener dokłada ~1%, a VBR i tak nie ma jednej wartości
pub(super) fn avg_kbps(bytes: Option<u64>, secs: Option<f64>) -> Option<u32> {
    let (b, s) = bytes.zip(secs.filter(|s| *s > 0.0))?;
    Some((b as f64 * 8.0 / s / 1000.0).round() as u32)
}

/// Adres źródła grającej talii; okno natywne nie ma elementu audio, z którego by go wzięło.
pub fn active_src() -> String {
    with(|st| st.decks[st.active].src.clone()).unwrap_or_default()
}

pub fn nerd(src: &str) -> Option<Nerd> {
    let e = engine()?;
    let st = e.st.lock().unwrap_or_else(|p| p.into_inner());
    let (i, d) = st
        .decks
        .iter()
        .enumerate()
        .find(|(_, d)| !src.is_empty() && d.src == src)?;
    let fmt = decode::fmt_of(i);
    let out_sr = output::sample_rate();
    let o = exclusive::out();
    // tempo i tonacja przechodzą przez resampler i WSOLA, więc wtedy próbki też nie są oryginalne
    let untouched =
        (st.rate - 1.0).abs() < 1e-6 && decode::PITCH_CENTS.load(Ordering::Relaxed) == 0;
    let (have, total) = d.buf.as_ref().map_or((0, None), |b| b.progress());
    let frames = d.out.queue().frames;
    Some(Nerd {
        codec: fmt.map(|f| f.codec),
        sample_rate: fmt.map(|f| f.sr),
        channels: fmt.map(|f| f.ch).filter(|c| *c > 0),
        output_rate: out_sr,
        output_bits: o.sample.bits(),
        output_float: o.sample == exclusive::Sample::F32,
        exclusive: o.exclusive,
        bit_perfect: untouched
            && !output::colored()
            && fmt.is_some_and(|f| exclusive::bit_perfect(f.sr, f.bits, f.ch, o)),
        bitrate_kbps: avg_kbps(total, d.dur),
        mime: d.buf.as_ref().map(|b| b.mime()).unwrap_or_default(),
        buffered_secs: frames as f64 / out_sr.max(1) as f64,
        downloaded_pct: total
            .filter(|t| *t > 0)
            .map(|t| (have as f64 * 100.0 / t as f64).min(100.0)),
        latency_ms: output::LATENCY_US.load(Ordering::Relaxed) as f64 / 1000.0,
        underruns: d.underruns,
    })
}
