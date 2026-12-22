// Korektor jak plugins/equalizer.ts: 15 pasm, presety, półka basu i profil słuchawek (PEQ) z prefs do silnika.
use crate::toast::{self, Tone};
use crate::ui::{SetHit, SetRow, SetSource};
use slint::{ModelRc, VecModel};
use std::cell::RefCell;
use zenith_player_lib::native_audio::{self as na, Cmd, PeqBand};
use zenith_player_lib::{self as zp, prefs};

const BANDS_KEY: &str = "zenith_eq_bands";
const PRESET_KEY: &str = "zenith_eq_preset";
const BASS_KEY: &str = "zenith_eq_bass";
const PEQ_KEY: &str = "zenith_peq";
pub const KEYS: [&str; 4] = [BANDS_KEY, PRESET_KEY, BASS_KEY, PEQ_KEY];
pub const MIN_DB: i32 = -12;
pub const MAX_DB: i32 = 12;
const BASS_MAX_DB: f64 = 12.0;
const FREQS: [f64; 15] = [
    25.0, 40.0, 63.0, 100.0, 160.0, 250.0, 400.0, 630.0, 1000.0, 1600.0, 2500.0, 4000.0, 6300.0,
    10000.0, 16000.0,
];
const LEGACY: [f64; 10] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
const BASS_BOOST: [f64; 15] = [
    0.0, 0.0, 0.0, 0.0, 0.0, -1.5, -1.0, 0.0, 0.0, 0.0, 0.5, 0.8, 0.8, 0.5, 0.3,
];
/// Kolejność listy presetów jak Object.keys(EQ_PRESETS).
const PRESETS: [(&str, [f64; 10]); 8] = [
    ("flat", [0.0; 10]),
    ("bass", [0.0; 10]),
    ("treble", [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 5.0, 6.0]),
    (
        "vocal",
        [-2.0, -2.0, -1.0, 1.0, 3.0, 4.0, 3.0, 1.0, 0.0, -1.0],
    ),
    (
        "rock",
        [4.0, 3.0, 1.0, -1.0, -2.0, -1.0, 1.0, 3.0, 4.0, 4.0],
    ),
    (
        "electronic",
        [5.0, 4.0, 1.0, 0.0, -2.0, 1.0, 0.0, 1.0, 4.0, 5.0],
    ),
    (
        "acoustic",
        [3.0, 2.0, 1.0, 1.0, 2.0, 2.0, 3.0, 3.0, 2.0, 1.0],
    ),
    (
        "loudness",
        [5.0, 3.0, 0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 3.0, 4.0],
    ),
];

/// fromLegacyBands: stare 10 pasm przeliczone na 15 po skali logarytmicznej, z dokładnością do 0,1 dB.
fn from_legacy(old: &[f64]) -> Vec<f64> {
    let lf: Vec<f64> = LEGACY.iter().map(|f| f.log2()).collect();
    FREQS
        .iter()
        .map(|f| {
            let x = f.log2();
            if x <= lf[0] {
                return old[0];
            }
            if x >= lf[lf.len() - 1] {
                return old[old.len() - 1];
            }
            let i = (0..lf.len() - 1).find(|&i| lf[i + 1] >= x).unwrap_or(0);
            let t = (x - lf[i]) / (lf[i + 1] - lf[i]);
            ((old[i] + (old[i + 1] - old[i]) * t) * 10.0).round() / 10.0
        })
        .collect()
}

fn preset_bands(name: &str) -> Option<Vec<f64>> {
    match name {
        "bass" => Some(BASS_BOOST.to_vec()),
        _ => PRESETS
            .iter()
            .find(|p| p.0 == name)
            .map(|p| from_legacy(&p.1)),
    }
}

fn preset_bass(name: &str) -> Option<f64> {
    (name == "bass").then_some(9.0)
}

pub fn preset() -> String {
    prefs::value(PRESET_KEY)
        .filter(|v| !v.is_empty())
        .unwrap_or("flat".into())
}

pub fn bands() -> Vec<f64> {
    let preset = preset();
    // nazwa presetu z basem zostaje, dopóki nikt nie ruszył suwaków, więc bierze aktualną krzywą
    if preset_bass(&preset).is_some() {
        return preset_bands(&preset).unwrap_or_default();
    }
    let saved: Option<Vec<f64>> =
        prefs::value(BANDS_KEY).and_then(|s| serde_json::from_str(&s).ok());
    let clamp = |v: Vec<f64>| {
        v.into_iter()
            .map(|x| x.clamp(f64::from(MIN_DB), f64::from(MAX_DB)))
            .collect()
    };
    match saved {
        Some(v) if v.len() == FREQS.len() => clamp(v),
        Some(v) if v.len() == LEGACY.len() => {
            preset_bands(&preset).unwrap_or_else(|| clamp(from_legacy(&v)))
        }
        _ => vec![0.0; FREQS.len()],
    }
}

pub fn bass() -> f64 {
    match prefs::value(BASS_KEY) {
        None => preset_bass(&preset()).unwrap_or(0.0),
        Some(v) => v.parse::<f64>().map_or(0.0, |v| v.clamp(0.0, BASS_MAX_DB)),
    }
}

struct Peq {
    name: String,
    preamp: f64,
    bands: Vec<PeqBand>,
}

// profil może przyjść z cudzej kopii zapasowej; jedna zła liczba zatrzymałaby cały tor dźwięku
fn peq() -> Option<Peq> {
    let v: serde_json::Value = serde_json::from_str(&prefs::value(PEQ_KEY)?).ok()?;
    let p = Peq {
        name: v["name"].as_str()?.to_string(),
        preamp: v["preamp"].as_f64()?,
        bands: serde_json::from_value(v["bands"].clone()).ok()?,
    };
    (p.preamp.is_finite()
        && p.bands
            .iter()
            .all(|b| b.q > 0.0 && b.freq > 0.0 && b.gain.is_finite()))
    .then_some(p)
}

thread_local! {
    static SENT_PEQ: RefCell<String> = const { RefCell::new(String::new()) };
}

/// push(): pasma i bas tylko przy włączonej wtyczce; PEQ tylko przy zmianie, bo przebudowa filtrów trzaska.
pub fn apply(on: bool) {
    let (bands, bass) = if on {
        (bands(), bass())
    } else {
        (vec![0.0; FREQS.len()], 0.0)
    };
    na::zaudio_cmd(Cmd::Eq { bands, bass });
    let p = if on { peq() } else { None };
    let (bands, preamp) = p.map_or((Vec::new(), 0.0), |p| (p.bands, p.preamp));
    let key = format!(
        "{preamp}|{}",
        serde_json::to_string(&bands).unwrap_or_default()
    );
    if SENT_PEQ.with(|s| s.replace(key.clone()) != key) {
        na::zaudio_set_peq(bands, preamp);
    }
}

fn save(bands: &[f64], preset: &str, bass: f64) {
    prefs::put(BANDS_KEY, &serde_json::to_string(bands).unwrap_or_default());
    prefs::put(PRESET_KEY, preset);
    prefs::put(BASS_KEY, &bass.to_string());
    apply(crate::settings::plugin_on("equalizer"));
}

fn signed(db: f64) -> String {
    if db > 0.0 {
        format!("+{db}")
    } else {
        db.to_string()
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

/// Lista presetów; „Własne” tylko wtedy, gdy suwaki odbiegają od presetu.
pub fn presets() -> (Vec<(String, String)>, String) {
    let t = zp::i18n::current();
    let mut opts: Vec<(String, String)> = PRESETS
        .iter()
        .map(|(k, _)| {
            (
                k.to_string(),
                t.find(&format!("eqP_{k}")).unwrap_or(k).to_string(),
            )
        })
        .collect();
    let cur = preset();
    if cur == "custom" {
        opts.push(("custom".into(), tr("eqCustom")));
    }
    (opts, cur)
}

pub fn choose(preset: &str) {
    if let Some(b) = preset_bands(preset) {
        save(&b, preset, preset_bass(preset).unwrap_or(0.0));
    }
}

pub fn set_bass(i: i32) {
    save(&bands(), "custom", f64::from(i).clamp(0.0, BASS_MAX_DB));
}

pub fn set_band(i: usize, db: i32) {
    let mut b = bands();
    if let Some(x) = b.get_mut(i) {
        *x = f64::from(db.clamp(MIN_DB, MAX_DB));
        save(&b, "custom", bass());
    }
}

// --- profil słuchawek (HeadphoneProfile.tsx): AutoEQ po nazwie albo plik ParametricEQ.txt ---

const FIND: &str = "equalizer:find";
const HITS: &str = "equalizer:hits";

#[derive(Default)]
struct Finder {
    query: String,
    hits: Vec<zp::PeqHit>,
    note: &'static str,
    // pobieranie profilu albo wybór pliku trwa
    busy: bool,
}

thread_local! {
    static FINDER: RefCell<Finder> = RefCell::default();
    static DEBOUNCE: slint::Timer = slint::Timer::default();
}

/// AutoEQ ma ten sam model z kilku pomiarów: jeden wiersz na model, pomiary jako przyciski.
fn models(hits: &[zp::PeqHit], active: &str) -> Vec<(String, Vec<SetSource>)> {
    let mut out: Vec<(String, Vec<SetSource>)> = Vec::new();
    for (at, h) in hits.iter().enumerate() {
        let source = SetSource {
            name: h.source.as_str().into(),
            at: at as i32,
            on: active == label(h),
        };
        match out.iter_mut().find(|m| m.0 == h.name) {
            Some(m) => m.1.push(source),
            None => out.push((h.name.clone(), vec![source])),
        }
    }
    out
}

fn label(h: &zp::PeqHit) -> String {
    format!("{} · {}", h.name, h.source)
}

fn fill_hits(r: &mut SetRow) {
    let active = peq().map(|p| p.name).unwrap_or_default();
    FINDER.with(|f| {
        let f = f.borrow();
        r.note = if f.note.is_empty() {
            "".into()
        } else {
            tr(f.note).into()
        };
        let hits: Vec<SetHit> = models(&f.hits, &active)
            .into_iter()
            .map(|(name, sources)| SetHit {
                name: name.into(),
                sources: ModelRc::new(VecModel::from(sources)),
            })
            .collect();
        r.hits = ModelRc::new(VecModel::from(hits));
    });
}

/// Pole wyszukiwarki; indeks AutoEQ pobiera się przy pierwszym szukaniu, więc nie pytamy przy każdym znaku.
pub fn text(id: &str, value: &str) -> bool {
    if id != FIND {
        return false;
    }
    let query: String = value.trim().chars().take(100).collect();
    let short = query.chars().count() < 2;
    FINDER.with(|f| {
        let mut f = f.borrow_mut();
        f.query = query.clone();
        if short {
            f.hits.clear();
        }
        f.note = if short || !f.hits.is_empty() {
            ""
        } else {
            "peqSearching"
        };
    });
    crate::settings::patch(HITS, fill_hits);
    DEBOUNCE.with(|t| {
        if short {
            return t.stop();
        }
        t.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_millis(400),
            move || search(query.clone()),
        );
    });
    true
}

fn search(query: String) {
    zp::rt::spawn(async move {
        let got = zp::autoeq_search(query.clone()).await;
        let _ = slint::invoke_from_event_loop(move || {
            let live = FINDER.with(|f| {
                let mut f = f.borrow_mut();
                if f.query != query {
                    return false;
                }
                f.note = match &got {
                    Ok(h) if h.is_empty() => "peqNoHits",
                    _ => "",
                };
                match got {
                    Ok(h) => f.hits = h,
                    Err(e) => failed(&e),
                }
                true
            });
            if live {
                crate::settings::patch(HITS, fill_hits);
            }
        });
    });
}

fn failed(e: &str) {
    toast::push_for(
        &format!("{}: {}", tr("peqFailed"), toast::error_text(e)),
        Tone::Error,
        6000,
    );
}

/// Pobranie albo odczyt poza wątkiem okna; udany profil zapisuje się i gra od razu.
fn load(
    name: String,
    job: impl std::future::Future<Output = Result<Option<(String, zp::PeqProfile)>, String>>
        + Send
        + 'static,
) {
    if FINDER.with(|f| std::mem::replace(&mut f.borrow_mut().busy, true)) {
        return;
    }
    crate::settings::refresh();
    zp::rt::spawn(async move {
        let got = job.await;
        let _ = slint::invoke_from_event_loop(move || {
            FINDER.with(|f| f.borrow_mut().busy = false);
            match got {
                Ok(Some((file, p))) => {
                    let name = if name.is_empty() { file } else { name };
                    set_profile(&name, &p);
                    FINDER.with(|f| *f.borrow_mut() = Finder::default());
                }
                Ok(None) => {}
                Err(e) => failed(&e),
            }
            crate::settings::refresh();
        });
    });
}

fn set_profile(name: &str, p: &zp::PeqProfile) {
    let mut v = serde_json::to_value(p).unwrap_or_default();
    v["name"] = name.into();
    prefs::put(PEQ_KEY, &v.to_string());
    apply(crate::settings::plugin_on("equalizer"));
}

/// Przycisk pomiaru na liście wyników.
pub fn item(id: &str, i: usize) -> bool {
    if id != HITS {
        return false;
    }
    if let Some(h) = FINDER.with(|f| f.borrow().hits.get(i).cloned()) {
        load(label(&h), async move {
            zp::autoeq_fetch(h.path).await.map(|p| Some((String::new(), p)))
        });
    }
    true
}

pub fn press(id: &str, which: i32) -> bool {
    match (id, which) {
        ("equalizer:peq", _) => {
            prefs::clear(PEQ_KEY);
            apply(crate::settings::plugin_on("equalizer"));
        }
        (FIND, 2) => load(String::new(), async {
            let picked = zp::rt::spawn_blocking(|| zp::pick_file_blocking("ParametricEQ", &["txt"]));
            let Some(path) = picked.await.ok().flatten() else {
                return Ok(None);
            };
            // limit rozmiaru sprawdza peq_parse; tu tylko tyle, żeby nie wczytać przypadkowego gigabajta
            if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1 << 20) {
                return Err("file too big".into());
            }
            let raw = std::fs::read(&path).map_err(|e| e.to_string())?;
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            zp::peq_parse(String::from_utf8_lossy(&raw).into_owned())
                .map(|p| Some((name.into_owned(), p)))
        }),
        (FIND, _) => {}
        _ => return false,
    }
    true
}

pub fn rows() -> Vec<SetRow> {
    let (opts, cur) = presets();
    let bass = bass();
    let levels: Vec<i32> = bands().iter().map(|b| b.round() as i32).collect();
    let profile = peq().map(|p| p.name);
    let mut hits = SetRow {
        id: HITS.into(),
        kind: 13,
        sub: 1,
        last: true,
        ..SetRow::default()
    };
    fill_hits(&mut hits);
    vec![
        SetRow {
            id: "equalizer:preset".into(),
            name: tr("eqPreset").into(),
            kind: 2,
            value: opts
                .into_iter()
                .find(|o| o.0 == cur)
                .map(|o| o.1)
                .unwrap_or_default()
                .into(),
            sub: 1,
            first: true,
            ..SetRow::default()
        },
        SetRow {
            id: "equalizer:bass".into(),
            name: tr("eqBass").into(),
            desc: tr("eqBassDesc").into(),
            kind: 4,
            steps: BASS_MAX_DB as i32 + 1,
            step: bass.round() as i32,
            value: format!("{} dB", signed(bass)).into(),
            sub: 1,
            ..SetRow::default()
        },
        SetRow {
            id: "equalizer:bands".into(),
            kind: 7,
            levels: ModelRc::new(VecModel::from(levels)),
            sub: 1,
            ..SetRow::default()
        },
        SetRow {
            id: "equalizer:peq".into(),
            name: tr("peqTitle").into(),
            desc: profile.clone().unwrap_or_else(|| tr("peqNone")).into(),
            kind: if profile.is_some() { 3 } else { 0 },
            button: tr("peqRemove").into(),
            sub: 1,
            ..SetRow::default()
        },
        SetRow {
            id: FIND.into(),
            desc: tr("peqDesc").into(),
            kind: 5,
            wide: true,
            value: FINDER.with(|f| f.borrow().query.clone()).into(),
            button: tr("peqSearch").into(),
            button_2: tr("peqLoad").into(),
            disabled: FINDER.with(|f| f.borrow().busy),
            sub: 1,
            ..SetRow::default()
        },
        hits,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_bands_spread_over_fifteen() {
        let b = from_legacy(&[0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 5.0, 6.0]);
        assert_eq!(b.len(), 15);
        assert_eq!((b[0], b[14]), (0.0, 6.0));
        // 1 kHz leży dokładnie na starym paśmie
        assert_eq!(b[8], 1.0);
        assert_eq!(preset_bands("bass").unwrap()[5], -1.5);
    }

    #[test]
    fn one_model_gathers_its_measurements() {
        let hit = |name: &str, source: &str| zp::PeqHit {
            name: name.into(),
            source: source.into(),
            path: String::new(),
        };
        let hits = [hit("HD 600", "oratory1990"), hit("HD 650", "Rtings"), hit("HD 600", "crinacle")];
        let m = models(&hits, "HD 600 · crinacle");
        assert_eq!(m.len(), 2);
        let first: Vec<_> = m[0].1.iter().map(|s| (s.at, s.on)).collect();
        assert_eq!(first, [(0, false), (2, true)]);
    }
}
