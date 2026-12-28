// Korektor: 15 pasm, presety, półka basu i profil słuchawek (PEQ) z prefs do silnika.
use crate::toast::{self, Tone};
use crate::ui::{SetHit, SetRow, SetSource};
use slint::{ModelRc, VecModel};
use std::cell::{Cell, RefCell};
use zenith_player_lib::native_audio::{self as na, Cmd, PeqBand};
use zenith_player_lib::{self as zp, prefs};

const BANDS_KEY: &str = "zenith_eq_bands";
const PRESET_KEY: &str = "zenith_eq_preset";
const BASS_KEY: &str = "zenith_eq_bass";
const PEQ_KEY: &str = "zenith_peq";
const FEED_KEY: &str = "zenith_crossfeed";
pub const PER_OUTPUT: &str = "zenith_eq_per_output";
const OUTPUTS: &str = "zenith_eq_outputs";
pub const KEYS: [&str; 6] = [BANDS_KEY, PRESET_KEY, BASS_KEY, PEQ_KEY, PER_OUTPUT, OUTPUTS];
/// To, co każde wyjście może mieć po swojemu.
const OWN: [&str; 5] = [BANDS_KEY, PRESET_KEY, BASS_KEY, PEQ_KEY, FEED_KEY];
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

/// Stare 10 pasm przeliczone na 15 po skali logarytmicznej, z dokładnością do 0,1 dB.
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

type Outputs = serde_json::Map<String, serde_json::Value>;

thread_local! {
    // wyjście, na którym naprawdę gra silnik; po odłączeniu słuchawek to głośniki, choć w ustawieniach stoją słuchawki
    static OUT: RefCell<String> = const { RefCell::new(String::new()) };
    static AGREED: Cell<bool> = const { Cell::new(false) };
}

fn outputs() -> Outputs {
    prefs::value(OUTPUTS)
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn per_output() -> bool {
    crate::sound::flag(PER_OUTPUT, false)
}

/// Nazwa wyjścia, którego dotyczą zmiany; None to wspólne ustawienie dla wszystkich.
fn scope() -> Option<String> {
    OUT.with(|o| Some(o.borrow().clone()))
        .filter(|n| per_output() && !n.is_empty())
}

/// Wyjście bez własnego wpisu gra wspólnym ustawieniem, dopóki ktoś czegoś na nim nie zmieni.
fn value(key: &str) -> Option<String> {
    match scope().and_then(|n| outputs().remove(&n)) {
        Some(own) => own[key].as_str().map(str::to_string),
        None => prefs::value(key),
    }
}

fn own_entry(all: &mut Outputs, name: &str, common: impl Fn(&str) -> Option<String>, set: &[(&str, Option<String>)]) {
    let own = all.entry(name).or_insert_with(|| {
        OWN.iter().map(|k| (k.to_string(), serde_json::json!(common(k)))).collect::<Outputs>().into()
    });
    for (k, v) in set {
        own[*k] = serde_json::json!(v);
    }
}

fn store(set: &[(&str, Option<String>)]) {
    if let Some(name) = scope() {
        let mut all = outputs();
        own_entry(&mut all, &name, prefs::value, set);
        return prefs::put(OUTPUTS, &serde_json::Value::Object(all).to_string());
    }
    for (k, v) in set {
        match v {
            Some(v) => prefs::put(k, v),
            None => prefs::clear(k),
        }
    }
}

/// Silnik przeszedł na inne wyjście: słuchawki dostają swój profil, a głośniki swój.
pub fn output_changed(name: &str) {
    if OUT.with(|o| o.replace(name.to_string()) != name) && per_output() {
        apply(crate::settings::plugin_on("equalizer"));
        crate::settings::refresh();
    }
}

/// Przed pierwszym dźwiękiem silnik nie zna jeszcze wyjścia, a pytanie systemu trwa, więc idzie obok wątku okna.
fn find_output() {
    if !OUT.with(|o| o.borrow().is_empty()) {
        return;
    }
    zp::rt::spawn_blocking(|| {
        let name = na::output_name();
        let _ = slint::invoke_from_event_loop(move || output_changed(&name));
    });
}

pub fn toggle_per_output() {
    if per_output() {
        prefs::clear(PER_OUTPUT);
    } else {
        prefs::put(PER_OUTPUT, "1");
        find_output();
    }
    apply(crate::settings::plugin_on("equalizer"));
}

pub fn crossfeed() -> bool {
    value(FEED_KEY).as_deref() == Some("1")
}

pub fn toggle_crossfeed() {
    let next = (!crossfeed()).then(|| "1".to_string());
    store(&[(FEED_KEY, next)]);
    apply(crate::settings::plugin_on("equalizer"));
}

/// Czy włączony korektor cokolwiek zmieni w dźwięku.
pub fn audible() -> bool {
    bass() > 0.0 || bands().iter().any(|b| *b != 0.0) || peq().is_some()
}

/// Bit-perfect kończy się na pierwszym efekcie, więc najpierw pytanie; `then` robi zmianę po zgodzie.
/// False znaczy, że nie ma o co pytać i zmianę robi wołający.
pub fn asks(then: impl FnOnce() + 'static) -> bool {
    if AGREED.get() || !na::bit_perfect() {
        return false;
    }
    let ask = crate::library::Ask {
        title: tr("bitPerfectAsk"),
        text: tr("bitPerfectAskText"),
        cancel: tr("bitPerfectKeep"),
        ok: tr("bitPerfectDrop"),
        ..Default::default()
    };
    crate::library::ask_free(ask, |_, which| {
        if which == 1 {
            AGREED.set(true);
            then();
            AGREED.set(false);
        }
        crate::settings::refresh();
    });
    true
}

pub fn preset() -> String {
    value(PRESET_KEY)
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
        value(BANDS_KEY).and_then(|s| serde_json::from_str(&s).ok());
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
    match value(BASS_KEY) {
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
    let v: serde_json::Value = serde_json::from_str(&value(PEQ_KEY)?).ok()?;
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
    if per_output() {
        find_output();
    }
    na::zaudio_cmd(Cmd::Crossfeed {
        strength: if crossfeed() { crate::sound::strength("crossfeed:strength") } else { 0 },
    });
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
    let heard = bass > 0.0 || bands.iter().any(|b| *b != 0.0);
    let (b, p) = (bands.to_vec(), preset.to_string());
    if heard && asks(move || save(&b, &p, bass)) {
        return;
    }
    store(&[
        (BANDS_KEY, serde_json::to_string(bands).ok()),
        (PRESET_KEY, Some(preset.to_string())),
        (BASS_KEY, Some(bass.to_string())),
    ]);
    // ruszony suwak bez słyszalnej zmiany wyglądał na zepsuty korektor
    if heard {
        crate::settings::set_plugin_on("equalizer", true);
    }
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

// --- profil słuchawek: AutoEQ po nazwie albo plik ParametricEQ.txt ---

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
                    // wybrany wynik znika z listy razem z fokusem
                    if !FINDER.take().query.is_empty() {
                        crate::settings::focus_field(FIND);
                    }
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
    keep_profile(v.to_string());
}

fn keep_profile(raw: String) {
    let again = raw.clone();
    if asks(move || keep_profile(again)) {
        return;
    }
    store(&[(PEQ_KEY, Some(raw))]);
    crate::settings::set_plugin_on("equalizer", true);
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
            store(&[(PEQ_KEY, None)]);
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
    let own = peq();
    // sam profil już gra, więc kreska pokazuje jego sumę z suwakiem i basem, a nie krzywe do dodawania w głowie
    let played = own.as_ref().map(|p| [&p.bands[..], &[na::bass_band(bass)]].concat());
    let marks: Vec<f32> = played.iter().flat_map(|p| {
        bands().into_iter().zip(FREQS).map(|(db, f)| (db + na::peq_gain(p, f)) as f32)
    }).collect();
    let profile = own.map(|p| p.name);
    let mut hits = SetRow {
        id: HITS.into(),
        kind: 13,
        sub: 1,
        last: true,
        ..SetRow::default()
    };
    fill_hits(&mut hits);
    let desc = match scope() {
        Some(name) => tr("eqPerOutputNow").replace("{name}", name.strip_prefix("sink:").unwrap_or(&name)),
        None => tr("eqPerOutputDesc"),
    };
    vec![
        SetRow {
            id: "equalizer:per-output".into(),
            name: tr("eqPerOutput").into(),
            desc: desc.into(),
            kind: 1,
            on: per_output(),
            sub: 1,
            first: true,
            ..SetRow::default()
        },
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
            marks: ModelRc::new(VecModel::from(marks)),
            sub: 1,
            ..SetRow::default()
        },
        SetRow {
            id: "equalizer:peq".into(),
            name: tr("peqTitle").into(),
            // opis chowa się w dymku, a nazwa wczytanego profilu ma być widoczna
            note: match &profile {
                Some(name) => format!("{name}. {}", tr("peqMarks")),
                None => tr("peqNone"),
            }
            .into(),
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
    fn an_output_keeps_its_own_curve_and_starts_from_the_common_one() {
        let common = |k: &str| (k == BASS_KEY).then(|| "3".to_string());
        let mut all = Outputs::new();
        own_entry(&mut all, "Buds", common, &[(PRESET_KEY, Some("rock".into()))]);
        assert_eq!((&all["Buds"][PRESET_KEY], &all["Buds"][BASS_KEY]), (&"rock".into(), &"3".into()));
        // drugie zapisanie nie wraca do wspólnych wartości, a wyczyszczony profil zostaje pusty
        own_entry(&mut all, "Buds", |_| Some("9".into()), &[(PEQ_KEY, None)]);
        assert_eq!((&all["Buds"][BASS_KEY], &all["Buds"][PEQ_KEY]), (&"3".into(), &serde_json::Value::Null));
        assert_eq!(all.len(), 1);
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
