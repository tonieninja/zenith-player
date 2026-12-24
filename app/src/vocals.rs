// Panel „Karaoke”: model rozdzielania głosu, pobieranie, karta graficzna i limit miejsca.
use crate::ui::{AppWindow, Lyrics, SetRow};
use slint::ComponentHandle;
use std::cell::RefCell;
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp, prefs};

const MODELS: [(&str, &str, &str); 3] = [
    ("light", "karaokeLight", "karaokeLightDesc"),
    ("balanced", "karaokeBalanced", "karaokeBalancedDesc"),
    ("best", "karaokeBest", "karaokeBestDesc"),
];
const LIMITS_MB: [u64; 6] = [256, 512, 1024, 2048, 5120, 10_240];
const MODEL_KEY: &str = "zenith_karaoke_model";
pub const LIMIT_KEY: &str = "zenith_karaoke_limit_mb";
pub const GPU_KEY: &str = "zenith_karaoke_gpu";
const OFF_KEY: &str = "zenith_karaoke_vocals_off";
const LEVEL_KEY: &str = "zenith_karaoke_vocals_level";
// model, przy którym użytkownik widział już, ile pamięci bierze
const MEMORY_KEY: &str = "zenith_karaoke_memory_seen";

#[derive(Default)]
struct St {
    // wybrany, ale jeszcze niepobrany model; karaoke liczy do tego czasu poprzednim
    picked: Option<String>,
    pct: Option<u32>,
    // początek pobierania i bajty z poprzedniej próby, do prędkości i czasu do końca
    since: Option<(std::time::Instant, f64)>,
    rate: String,
    error: String,
    used: Option<u64>,
    // zadanie grającego utworu (id, procent); puste id to pobieranie modelu
    job: Option<(String, u32)>,
    // stan i model z ostatniego wysłania, żeby przełączenie otworzyło grający utwór od nowa
    was: Option<(bool, String)>,
    sent: String,
}

thread_local! {
    static ST: Box<RefCell<St>> = Box::default();
    static MAIN: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn model() -> String {
    let saved = prefs::value(MODEL_KEY).unwrap_or_default();
    if MODELS.iter().any(|m| m.0 == saved) {
        saved
    } else {
        "light".into()
    }
}

/// Ile pamięci bierze osobny proces w trakcie liczenia; na samym procesorze więcej niż na karcie.
fn memory(model: &str, gpu: bool) -> String {
    let gb = match (model, gpu) {
        ("best", true) => 4.0,
        ("best", false) => 6.4,
        ("balanced", true) => 2.1,
        ("balanced", false) => 4.5,
        (_, true) => 1.2,
        (_, false) => 0.9,
    };
    let name = MODELS.iter().find(|m| m.0 == model).unwrap_or(&MODELS[0]).1;
    tr("karaokeMemory")
        .replace("{name}", &tr(name))
        .replace("{size}", &crate::library::format_bytes((gb * 1024.0 * 1024.0 * 1024.0) as u64))
}

fn on_gpu() -> bool {
    zp::karaoke_status_native().gpu && crate::sound::flag(GPU_KEY, true)
}

fn limit() -> u64 {
    prefs::value(LIMIT_KEY)
        .and_then(|s| s.parse().ok())
        .filter(|mb| LIMITS_MB.contains(mb))
        .unwrap_or(512)
}

fn limit_label(mb: u64) -> String {
    if mb < 1024 {
        format!("{mb} MB")
    } else {
        format!("{} GB", mb / 1024)
    }
}

fn row(id: &str) -> SetRow {
    SetRow {
        id: format!("karaoke:{id}").into(),
        sub: 1,
        ..SetRow::default()
    }
}

pub fn rows() -> Vec<SetRow> {
    let st = zp::karaoke_status_native();
    let mut rows = Vec::new();
    if !st.supported {
        rows.push(SetRow {
            desc: tr("settingNotHere").into(),
            first: true,
            last: true,
            ..row("none")
        });
        return rows;
    }
    let (picked, pct, rate, error, used) = ST.with(|s| {
        let s = s.borrow();
        let mic = s.job.as_ref().filter(|(id, _)| id.is_empty()).map(|j| j.1);
        (s.picked.clone().unwrap_or_else(model), s.pct.or(mic), s.rate.clone(), s.error.clone(), s.used)
    });
    let used = used.unwrap_or_else(|| {
        let u = zp::karaoke_set_limit(limit());
        ST.with(|s| s.borrow_mut().used = Some(u));
        u
    });
    let (_, name, about) = MODELS.iter().find(|m| m.0 == picked).copied().unwrap_or(MODELS[0]);
    rows.push(SetRow {
        desc: tr("karaokeHow").into(),
        first: true,
        ..row("how")
    });
    rows.push(SetRow {
        kind: 2,
        name: tr("karaokeModel").into(),
        desc: tr(about).into(),
        value: tr(name).into(),
        ..row("model")
    });
    rows.push(SetRow {
        desc: memory(&picked, st.gpu && crate::sound::flag(GPU_KEY, true)).into(),
        ..row("memory")
    });
    if let Some(m) = st.models.iter().find(|m| m.id == picked && !m.installed) {
        rows.push(SetRow {
            kind: 3,
            name: tr("karaokeNeedsDownload").into(),
            button: match pct {
                None => tr("karaokeDownload").replace("{mb}", &m.download_mb.to_string()),
                Some(p) => tr("karaokeDownloading").replace("{pct}", &p.to_string()) + &rate,
            }
            .into(),
            disabled: pct.is_some(),
            ..row("install")
        });
    }
    if st.gpu {
        rows.push(SetRow {
            kind: 1,
            on: crate::sound::flag(GPU_KEY, true),
            name: tr("karaokeGpu").into(),
            desc: tr("karaokeGpuDesc").into(),
            ..row("gpu")
        });
    }
    if st.models.iter().any(|m| m.installed) {
        rows.push(SetRow {
            kind: 2,
            name: tr("karaokeLimit").into(),
            desc: tr("karaokeLimitDesc")
                .replace("{size}", &crate::library::format_bytes(used))
                .into(),
            value: limit_label(limit()).into(),
            ..row("limit")
        });
        rows.push(SetRow {
            kind: 3,
            name: tr("karaokeInstalled").into(),
            button: tr("karaokeRemove").into(),
            ..row("remove")
        });
    }
    if !error.is_empty() {
        rows.push(SetRow {
            desc: error.into(),
            ..row("error")
        });
    }
    rows.push(SetRow {
        desc: tr("karaokeCredit").into(),
        last: true,
        ..row("credit")
    });
    rows
}

pub fn select_of(id: &str) -> Option<(Vec<(String, String)>, String)> {
    match id {
        "karaoke:model" => Some((
            MODELS.iter().map(|m| (m.0.to_string(), tr(m.1))).collect(),
            ST.with(|s| s.borrow().picked.clone()).unwrap_or_else(model),
        )),
        "karaoke:limit" => Some((
            LIMITS_MB.iter().map(|mb| (mb.to_string(), limit_label(*mb))).collect(),
            limit().to_string(),
        )),
        _ => None,
    }
}

pub fn choose(id: &str, value: &str) -> bool {
    match id {
        "karaoke:model" => {
            let installed = zp::karaoke_status_native()
                .models
                .iter()
                .any(|m| m.id == value && m.installed);
            ST.with(|s| s.borrow_mut().picked = Some(value.to_string()));
            if installed {
                prefs::put(MODEL_KEY, value);
                queue_changed();
            }
        }
        "karaoke:limit" => {
            prefs::put(LIMIT_KEY, value);
            limits_changed();
        }
        _ => return false,
    }
    true
}

/// Nowy limit miejsca albo wybór karty graficznej zapisany w ustawieniach.
pub fn limits_changed() {
    let used = zp::karaoke_set_limit(limit());
    ST.with(|s| s.borrow_mut().used = Some(used));
    apply();
}

pub fn toggle(id: &str) -> bool {
    if id != "karaoke:gpu" {
        return false;
    }
    let on = crate::sound::flag(GPU_KEY, true);
    prefs::put(GPU_KEY, if on { "0" } else { "1" });
    apply();
    true
}

pub fn press(id: &str) -> bool {
    match id {
        "karaoke:install" => {
            let picked = ST.with(|s| {
                let mut s = s.borrow_mut();
                s.error.clear();
                s.pct = Some(0);
                // mikrofon nad tekstem pokazuje to samo pobieranie i nie zaczyna drugiego
                if !vocals_off() {
                    s.job = Some((String::new(), 0));
                }
                s.since = None;
                s.rate.clear();
                s.picked.clone().unwrap_or_else(model)
            });
            zp::rt::spawn(async move {
                let r = zp::karaoke_install_native(&picked).await;
                let _ = slint::invoke_from_event_loop(move || {
                    ST.with(|s| {
                        let mut s = s.borrow_mut();
                        s.pct = None;
                        s.job = s.job.take().filter(|(id, _)| !id.is_empty());
                        match r {
                            Ok(()) => prefs::put(MODEL_KEY, &picked),
                            Err(e) => s.error = crate::toast::error_text(&e),
                        }
                    });
                    queue_changed();
                    crate::settings::refresh();
                });
            });
        }
        "karaoke:remove" => {
            // najpierw wraca zwykła wersja, bo za chwilę nie będzie z czego grać podkładu
            set_off(false);
            zp::karaoke_remove_all();
            ST.with(|s| s.borrow_mut().used = Some(0));
        }
        _ => return false,
    }
    true
}

fn vocals_off() -> bool {
    prefs::value(OFF_KEY).as_deref() == Some("1")
}

fn level() -> i32 {
    prefs::value(LEVEL_KEY)
        .and_then(|v| v.parse::<f64>().ok())
        .map_or(0, |v| (v.round() as i32).clamp(0, 100))
}

pub fn install(w: &AppWindow) {
    MAIN.with(|m| *m.borrow_mut() = w.as_weak());
    let l = w.global::<Lyrics>();
    l.on_karaoke_level_set(|v| {
        prefs::put(LEVEL_KEY, &v.clamp(0, 100).to_string());
        apply();
        paint();
    });
    paint();
}

/// Przycisk, jego puls i suwak w narzędziach tekstu.
fn paint() {
    let Some(w) = MAIN.with(|m| m.borrow().upgrade()) else { return };
    let l = w.global::<Lyrics>();
    let cur = headless::current_track()["id"].as_str().unwrap_or("").to_string();
    let (job, rate) = ST.with(|s| (s.borrow().job.clone(), s.borrow().rate.clone()));
    let job = job.filter(|(id, _)| id.is_empty() || *id == cur);
    l.set_karaoke_shown(true);
    l.set_karaoke_on(vocals_off());
    l.set_karaoke_busy(job.is_some());
    l.set_karaoke_installing(job.as_ref().is_some_and(|(id, _)| id.is_empty()));
    l.set_karaoke_pct(job.as_ref().map_or(0, |j| j.1 as i32));
    l.set_karaoke_level(level());
    l.set_karaoke_label(label(vocals_off(), job.as_ref(), &rate).into());
}

/// Co przycisk zrobi albo co właśnie liczy; puste id to pobieranie modelu.
fn label(off: bool, job: Option<&(String, u32)>, rate: &str) -> String {
    let pct = |key: &str, p: u32| tr(key).replace("{pct}", &p.to_string());
    match job {
        Some((id, p)) if id.is_empty() => pct("karaokeDownloading", *p) + rate,
        _ if !off => tr("karaokeVocals"),
        Some((_, p)) => pct("karaokePreparing", *p),
        None => tr("karaokeVocalsBack"),
    }
}

/// Bieżący i dwa następne idą do rozdzielania; zmiana stanu otwiera grający utwór od nowa.
pub fn apply() {
    let m = model();
    // włączone karaoke bez modelu świeciłoby mikrofonem i nic nie liczyło
    if vocals_off() && !zp::karaoke_status_native().models.iter().any(|x| x.id == m && x.installed) {
        zp::diag::warn(format!("[karaoke] turned off, the {m} model is gone"));
        prefs::put(OFF_KEY, "0");
    }
    let on = vocals_off();
    let (_, next) = headless::upcoming(2);
    let mut ids: Vec<String> = Vec::new();
    let now = headless::current_track();
    ids.extend(now["id"].as_str().map(str::to_string));
    ids.extend(next.iter().filter_map(|t| t["id"].as_str().map(str::to_string)));
    let gpu = crate::sound::flag(GPU_KEY, true);
    let key = format!("{on}|{m}|{gpu}|{}|{}|{}", limit(), level(), ids.join(","));
    let (was, same) = ST.with(|s| {
        let mut s = s.borrow_mut();
        let same = s.sent == key;
        s.sent = key;
        (s.was.replace((on, m.clone())), same)
    });
    let was_on = was.as_ref().is_some_and(|w| w.0);
    if same || (!on && !was_on) {
        return;
    }
    // stan z poprzedniej sesji to nie przełączenie: silnik i tak otwiera utwory już z właściwym źródłem
    let changed = was.is_some_and(|(o, wm)| o != on || wm != m);
    let choice = zp::KaraokeChoice {
        on,
        vocals: level() as f32 / 100.0,
        limit_mb: limit(),
        model: m,
        gpu,
    };
    let first = ids.first().cloned();
    let ready = zp::karaoke_set_native(ids, choice).unwrap_or_else(|e| {
        zp::diag::warn(format!("[karaoke] not applied: {e}"));
        Vec::new()
    });
    if changed && first.is_some_and(|id| ready.contains(&id)) {
        headless::reopen();
    }
}

pub fn queue_changed() {
    apply();
    paint();
}

/// Mikrofon w narzędziach tekstu: pierwsze włączenie pobiera model.
pub fn toggle_vocals() {
    // drugi klik w trakcie pobierania modelu zaczynałby je od nowa i kończył błędem „busy”
    if ST.with(|s| s.borrow().job.as_ref().is_some_and(|(id, _)| id.is_empty())) {
        return;
    }
    let next = !vocals_off();
    if !next {
        ST.with(|s| s.borrow_mut().job = None);
        set_off(false);
        return;
    }
    let st = zp::karaoke_status_native();
    if !st.supported {
        crate::toast::push(&tr("settingNotHere"), crate::toast::Tone::Error);
        return;
    }
    let m = model();
    let installed = st.models.iter().any(|x| x.id == m && x.installed);
    // model wybrany w Ustawieniach, ale niepobrany, jest ważniejszy od domyślnego
    let picked = ST.with(|s| s.borrow().picked.clone()).filter(|_| !installed);
    let m = picked.unwrap_or(m);
    if prefs::value(MEMORY_KEY).as_deref() != Some(&m) {
        let ask = crate::library::Ask {
            title: tr("karaokeVocals"),
            text: memory(&m, on_gpu()),
            ok: match st.models.iter().find(|x| x.id == m && !x.installed) {
                Some(x) => tr("karaokeDownload").replace("{mb}", &x.download_mb.to_string()),
                None => tr("ytmHistoryAskYes"),
            },
            cancel: tr("pmCancel"),
            ..Default::default()
        };
        crate::library::ask_free(ask, move |_, which| {
            if which == 1 {
                prefs::put(MEMORY_KEY, &m);
                toggle_vocals();
            }
        });
        return;
    }
    if installed {
        set_off(true);
        return;
    }
    let id = m.clone();
    ST.with(|s| {
        let mut s = s.borrow_mut();
        (s.job, s.since) = (Some((String::new(), 0)), None);
        s.rate.clear();
    });
    paint();
    let task = zp::rt::spawn(async move { zp::karaoke_install_native(&m).await });
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        ST.with(|s| s.borrow_mut().job = None);
        match got {
            Ok(()) => {
                prefs::put(MODEL_KEY, &id);
                set_off(true);
            }
            Err(e) => {
                crate::toast::push(&crate::toast::error_text(&e), crate::toast::Tone::Error);
                paint();
            }
        }
    });
}

fn track_event(p: &serde_json::Value) {
    let id = p["id"].as_str().unwrap_or("");
    if p["kind"] == "ready" {
        ST.with(|s| s.borrow_mut().used = None);
        if crate::settings::is_open("karaoke") {
            crate::settings::refresh();
        }
    }
    if id != headless::current_track()["id"].as_str().unwrap_or("") {
        return;
    }
    let on = vocals_off();
    match p["kind"].as_str().unwrap_or("") {
        // przerwane zadanie nie wysyła już zdarzenia, więc spóźniony postęp po wyłączeniu nie może wrócić
        "progress" if on => {
            let pct = (p["value"].as_f64().unwrap_or(0.0) * 100.0).floor() as u32;
            let job = Some((id.to_string(), pct));
            if ST.with(|s| s.borrow_mut().job.replace((id.to_string(), pct))) == job {
                return;
            }
        }
        "progress" => return,
        kind => {
            ST.with(|s| s.borrow_mut().job = None);
            if kind == "ready" && on {
                headless::reopen();
            } else if on {
                failed(p, "karaokeFailed");
            }
        }
    }
    paint();
}

pub fn failed(event: &serde_json::Value, key: &str) {
    use crate::toast::{push, push_action, Tone};
    let vc = &event["vc"];
    let (Some(arch), Some(url)) = (vc["arch"].as_str(), vc["url"].as_str()) else {
        let why = match event["maxMin"].as_u64() {
            Some(min) => tr("karaokeTooLong").replace("{min}", &min.to_string()),
            None => tr(key),
        };
        push(&why, Tone::Error);
        return;
    };
    let url = url.to_string();
    push_action(
        &tr("karaokeNeedsVc").replace("{arch}", arch),
        Tone::Error,
        8000,
        &tr("karaokeVcDownload"),
        move |_| {
            let _ = open::that_detached(&url);
        },
    );
}

fn set_off(on: bool) {
    prefs::put(OFF_KEY, if on { "1" } else { "0" });
    apply();
    paint();
}

/// Zdarzenie „zenith-karaoke” z silnika: postęp pobierania modelu i rozdzielania grającego utworu.
pub fn on_event(payload: &serde_json::Value) {
    if payload["kind"] == "lighter" {
        let text = tr("karaokeLighter").replace("{name}", &tr("karaokeLight"));
        crate::toast::push(&text, crate::toast::Tone::Info);
        return;
    }
    if payload["kind"] == "slow" {
        crate::toast::push(&tr("karaokeSlow"), crate::toast::Tone::Info);
        return;
    }
    if payload["kind"] != "install" {
        track_event(payload);
        return;
    }
    let (done, total) = (payload["done"].as_f64().unwrap_or(0.0), payload["total"].as_f64().unwrap_or(0.0));
    if total <= 0.0 {
        return;
    }
    let pct = (done / total * 100.0).floor() as u32;
    let changed = ST.with(|s| {
        let mut s = s.borrow_mut();
        let (since, from) = *s.since.get_or_insert_with(|| (std::time::Instant::now(), done));
        s.rate = rate(done - from, total - from, since.elapsed().as_secs_f64());
        let changed = s.pct.is_some() && s.pct != Some(pct);
        if s.pct.is_some() {
            s.pct = Some(pct);
        }
        changed
    });
    // pobieranie zaczęte mikrofonem nad tekstem pokazuje postęp w jego etykiecie
    let mic = ST.with(|s| match &mut s.borrow_mut().job {
        Some((id, p)) if id.is_empty() && *p != pct => {
            *p = pct;
            true
        }
        _ => false,
    });
    if mic {
        paint();
    }
    if (changed || mic) && crate::settings::is_open("karaoke") {
        crate::settings::refresh();
    }
}

/// Dopisek do procentów: prędkość i czas do końca, gdy jest już z czego je policzyć.
pub fn rate(done: f64, total: f64, secs: f64) -> String {
    let speed = done / secs;
    if secs < 1.0 || speed < 1000.0 {
        return String::new();
    }
    let left = ((total - done) / speed).ceil() as u64;
    format!(" · {:.1} MB/s · {}:{:02}", speed / 1e6, left / 60, left % 60)
}

#[cfg(test)]
mod tests {
    use super::{label, rate, tr};

    #[test]
    fn a_download_says_how_fast_it_goes_and_how_long_is_left() {
        assert_eq!(rate(60e6, 465e6, 2.0), " · 30.0 MB/s · 0:14");
        assert_eq!(rate(1e6, 465e6, 0.2), "");
        assert_eq!(rate(0.0, 465e6, 5.0), "");
    }

    #[test]
    fn mic_label_says_what_happens_next() {
        assert_eq!(label(false, None, ""), tr("karaokeVocals"));
        assert_eq!(label(true, None, ""), tr("karaokeVocalsBack"));
        assert!(label(true, Some(&("a".into(), 42)), "").contains("42"));
        // pobieranie modelu wygrywa także wtedy, gdy wokal jest jeszcze włączony
        let wait = " · 30.0 MB/s · 0:14";
        assert_eq!(label(false, Some(&(String::new(), 7)), wait), tr("karaokeDownloading").replace("{pct}", "7") + wait);
    }
}
