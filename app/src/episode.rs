// Opis odcinka w „Co gra”: czasy przewijają, a linki otwiera przeglądarka.
use crate::ui::{AppWindow, Episode, Now};
use serde_json::{json, Value};
use slint::{ComponentHandle, StyledText};
use std::cell::RefCell;
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp, innertube};

#[derive(Default)]
struct St {
    id: String,
    // odcinek, o który już zapytano; ponowne pokazanie panelu nie pyta drugi raz
    asked: String,
    seq: u64,
    text: Option<String>,
    links: Vec<String>,
    duration: f32,
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

/// Odcinek niesie nazwę audycji w polu `show`, a raz zapamiętany jest znany po samym id.
pub fn is_episode(t: &Value) -> bool {
    t.get("show").is_some_and(|s| !s.is_null()) || known(t["id"].as_str().unwrap_or(""))
}

// {id: [sekunda, długość, audycja]}, najdawniej słuchane z przodu (preserve_order)
const SPOTS_KEY: &str = "zenith_episodes";
const KEEP: usize = 300;
// krótsze odsłuchanie to sprawdzenie, a ostatnia minuta to zwykle napisy końcowe
const STARTED: f64 = 30.0;
const ENDING: f64 = 60.0;

thread_local! {
    static SPOTS: RefCell<Option<serde_json::Map<String, Value>>> = const { RefCell::new(None) };
    // id, sekunda ostatniego zapisu, czy już wznowiony
    static PLAYING: RefCell<(String, f64, bool)> = RefCell::default();
}

fn spots<R>(f: impl FnOnce(&mut serde_json::Map<String, Value>) -> R) -> R {
    SPOTS.with(|s| {
        let mut s = s.borrow_mut();
        let map = s.get_or_insert_with(|| {
            zp::prefs::value(SPOTS_KEY)
                .and_then(|v| serde_json::from_str(&v).ok())
                .unwrap_or_default()
        });
        f(map)
    })
}

fn spot(id: &str) -> (f64, f64) {
    spots(|m| {
        let v = m.get(id);
        let n = |i: usize| v.and_then(|v| v[i].as_f64()).unwrap_or(0.0);
        (n(0), n(1))
    })
}

// długa piosenka też ma tu swoje miejsce, ale bez audycji; uznana za odcinek traciła tekst i swoje tempo
fn known(id: &str) -> bool {
    !id.is_empty() && spots(|m| m.get(id).is_some_and(|v| v[2].as_str().is_some_and(|s| !s.is_empty())))
}

/// Audycja do zapamiętania; „?” to odcinek, którego audycji YouTube nie podał.
fn show_of(t: &Value) -> Option<&str> {
    t["show"].as_str().map(|s| if s.is_empty() { "?" } else { s })
}

/// Przesłuchany do końca ma sekundę równą długości.
pub fn remember(t: &Value, at: f64, length: f64) {
    let id = t["id"].as_str().unwrap_or("").to_string();
    if id.is_empty() {
        return;
    }
    let pos = heard_at(at, length);
    let changed = spots(|m| {
        let show = show_of(t).map(str::to_string);
        let show = show.or_else(|| m.get(&id).and_then(|v| v[2].as_str()).map(str::to_string)).unwrap_or_default();
        let next = json!([pos, length, show]);
        if m.get(&id) == Some(&next) {
            return false;
        }
        let mut all: Vec<(String, Value)> = std::mem::take(m).into_iter().filter(|(k, _)| *k != id).collect();
        all.push((id, next));
        *m = all.into_iter().rev().take(KEEP).rev().collect();
        true
    });
    if changed {
        zp::prefs::put(SPOTS_KEY, &spots(|m| Value::Object(m.clone()).to_string()));
    }
}

/// Miejsca w odcinkach przesłuchiwanych na drugim komputerze.
pub fn synced(items: Vec<zp::sync::Item>) {
    if items.is_empty() {
        return;
    }
    spots(|m| {
        for (_, id, _, dead, v) in &items {
            m.shift_remove(id);
            if !dead {
                m.insert(id.clone(), v.clone());
            }
        }
    });
    let body = spots(|m| Value::Object(m.clone()).to_string());
    zp::rt::spawn_blocking(move || {
        zp::prefs::put(SPOTS_KEY, &body);
        zp::sync::recorded(items);
    });
}

fn heard_at(at: f64, length: f64) -> f64 {
    if length > 0.0 && length - at < ENDING {
        length
    } else if at < STARTED {
        0.0
    } else {
        at.floor()
    }
}

/// Od której sekundy grać; przesłuchany do końca zaczyna się od nowa.
pub fn start(id: &str) -> f64 {
    let (at, length) = spot(id);
    if length > 0.0 && at >= length {
        0.0
    } else {
        at
    }
}

/// 0 to przesłuchany, None to niezaczęty.
/// Przesłuchany do końca.
pub fn heard(id: &str) -> bool {
    minutes_left(id) == Some(0)
}

fn minutes_left(id: &str) -> Option<u64> {
    let (at, length) = spot(id);
    left_of(at, length)
}

fn left_of(at: f64, length: f64) -> Option<u64> {
    if at <= 0.0 || length <= 0.0 {
        return None;
    }
    Some(if at >= length { 0 } else { (((length - at) / 60.0).round() as u64).max(1) })
}

/// „ • data • długość • zostało N min” po audycji; `timed` pomija długość, którą pokazuje kolumna czasu.
pub fn note(t: &Value, timed: bool) -> String {
    if !t.get("show").is_some_and(|s| !s.is_null()) {
        return String::new();
    }
    let mut note = t["note"].as_str().unwrap_or("").to_string();
    if timed && t["durationSec"].as_f64().is_some_and(|d| d > 0.0) {
        note = note.split(" • ").next().unwrap_or("").to_string();
    }
    let tr = |k: &str| zp::i18n::current().get(k).to_string();
    let heard = match minutes_left(t["id"].as_str().unwrap_or("")) {
        None => String::new(),
        Some(0) => tr("episodeHeard"),
        Some(n) => tr("episodeLeft").replace("{n}", &n.to_string()),
    };
    let out: String = [note, heard].into_iter().filter(|x| !x.is_empty()).map(|x| format!(" • {x}")).collect();
    // bez autora audycji podpis zaczynałby się od kropki
    let first = ["artist", "playCount"].iter().all(|k| t[*k].as_str().unwrap_or("").is_empty());
    out.strip_prefix(if first { " • " } else { "" }).unwrap_or(&out).to_string()
}

// miksy, sety i słuchowiska; zwykły długi utwór wznowiony od środka by przeszkadzał
const LONG: f64 = 20.0 * 60.0;

/// Co 5 s zapis miejsca odcinka, a nowy odcinek wraca tam, gdzie skończono.
pub fn progress(track: &Value, t: f64, length: f64, ready: bool) {
    let id = track["id"].as_str().unwrap_or("");
    let show = is_episode(track);
    let episode = show || length >= LONG;
    let resume = PLAYING.with(|p| {
        let mut p = p.borrow_mut();
        if p.0 != id {
            *p = (id.to_string(), -1e9, false);
        }
        if !episode || !ready || p.2 {
            return None;
        }
        p.2 = true;
        // utwór wznowiony z sesji już stoi w swoim miejscu
        let at = start(id);
        (at > 0.0 && t < 5.0).then(|| {
            p.1 = at;
            at
        })
    });
    if let Some(at) = resume {
        if !show {
            let (tr, id) = (|k: &str| zp::i18n::current().get(k).to_string(), id.to_string());
            let from = tr("longResumed").replace("{time}", &crate::player::clock(at));
            crate::toast::push_action(&from, crate::toast::Tone::Info, 8000, &tr("longFromStart"), move |_| {
                if headless::current_track()["id"] == id.as_str() {
                    headless::action("seek:0");
                }
            });
        }
        return headless::action(&format!("seek:{at}"));
    }
    // przed dźwiękiem zapis zera skasowałby miejsce, w którym skończono
    if !ready {
        return;
    }
    let due = PLAYING.with(|p| {
        let mut p = p.borrow_mut();
        let due = episode && length > 0.0 && (t - p.1).abs() >= 5.0 && !zp::native_audio::is_private();
        if due {
            p.1 = t;
        }
        due
    });
    if due {
        remember(track, t, length);
    }
}

/// Co tyknięcie paska: nowy utwór przełącza zakładkę, a znana długość zmienia, które czasy są linkami.
pub fn on_tick(w: &AppWindow, track: &Value) {
    let id = track["id"].as_str().unwrap_or("");
    let duration = w.global::<Now>().get_duration();
    let (changed, redraw) = ST.with(|st| {
        let mut st = st.borrow_mut();
        if st.id != id {
            *st = St {
                id: id.to_string(),
                seq: st.seq + 1,
                duration,
                ..St::default()
            };
            return (true, false);
        }
        let redraw = st.text.is_some() && (st.duration - duration).abs() >= 1.0;
        st.duration = duration;
        (false, redraw)
    });
    if changed {
        let e = w.global::<Episode>();
        e.set_on(is_episode(track));
        e.set_state(0);
    }
    if redraw {
        render(w);
    }
}

fn wanted() {
    let track = headless::current_track();
    let id = track["id"].as_str().unwrap_or("").to_string();
    if !is_episode(&track) {
        return;
    }
    let seq = ST.with(|st| {
        let mut st = st.borrow_mut();
        if st.asked == id {
            return None;
        }
        st.asked = id.clone();
        Some(st.seq)
    });
    let Some(seq) = seq else { return };
    with_window(|w| w.global::<Episode>().set_state(0));
    zp::rt::spawn(async move {
        // plik z dysku i utwór z własnego serwera nie mają opisu na YouTube
        let own = id.ends_with(['L', 'S', 'R']);
        let res = if own { Ok(String::new()) } else { innertube::episode_about_native(id).await };
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|st| st.borrow().seq) != seq {
                return;
            }
            match res {
                Ok(text) => {
                    ST.with(|st| st.borrow_mut().text = Some(text));
                    with_window(render);
                }
                Err(e) => {
                    zp::diag::warn(format!("[app] episode about: {e}"));
                    with_window(|w| w.global::<Episode>().set_state(3));
                }
            }
        });
    });
}

fn render(w: &AppWindow) {
    let e = w.global::<Episode>();
    let Some((text, duration)) = ST.with(|st| {
        let st = st.borrow();
        st.text.clone().map(|t| (t, st.duration as f64))
    }) else {
        return;
    };
    if text.trim().is_empty() {
        e.set_state(2);
        return;
    }
    let (md, links) = markdown(&text, duration);
    ST.with(|st| st.borrow_mut().links = links);
    let styled =
        StyledText::from_markdown(&md).unwrap_or_else(|_| StyledText::from_plain_text(&text));
    e.set_text(styled);
    e.set_state(1);
}

/// Łamie wiersze jak w opisie; adres to link „u<numer>”, bo w markdownie celu nie da się bezpiecznie zapisać.
fn markdown(text: &str, duration: f64) -> (String, Vec<String>) {
    let mut links = Vec::new();
    let lines: Vec<String> = text
        .trim()
        .lines()
        .map(|l| {
            let l = l.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut out = String::new();
            let mut rest = l.as_str();
            while let Some((at, len)) = find_link(rest) {
                out.push_str(&crate::comments::line(&rest[..at], duration));
                let url = &rest[at..at + len];
                out.push_str(&format!(
                    "[{}](u{})",
                    crate::comments::escape(url),
                    links.len()
                ));
                links.push(url.to_string());
                rest = &rest[at + len..];
            }
            out.push_str(&crate::comments::line(rest, duration));
            out
        })
        .collect();
    // ukośnik na końcu wiersza to twarde złamanie, także pustego wiersza
    (lines.join("\\\n"), links)
}

/// LINK z EpisodeAbout: http(s):// i znaki do spacji, bez kropki, przecinka czy nawiasu na końcu.
fn find_link(s: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(i) = s[from..].find("http").map(|i| i + from) {
        let tail = &s[i..];
        let head = ["https://", "http://"]
            .iter()
            .find(|p| tail.starts_with(**p));
        if let Some(head) = head {
            let body = &tail[head.len()..];
            let end = body
                .find(|c: char| c.is_whitespace() || "<>\"".contains(c))
                .unwrap_or(body.len());
            let trimmed = body[..end].trim_end_matches(|c: char| ".,;:!?)]".contains(c));
            if trimmed.chars().count() >= 2 {
                return Some((i, head.len() + trimmed.len()));
            }
        }
        from = i + 4;
    }
    None
}

fn on_link(link: &str) {
    if let Some(t) = link.strip_prefix('t').and_then(|t| t.parse::<f64>().ok()) {
        headless::api_command(&json!({ "cmd": "seek", "value": t }));
        crate::player::poke();
        return;
    }
    let url = link
        .strip_prefix('u')
        .and_then(|i| i.parse::<usize>().ok())
        .and_then(|i| ST.with(|st| st.borrow().links.get(i).cloned()));
    if let Some(url) = url {
        let _ = open::that_detached(url);
    }
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let e = w.global::<Episode>();
    e.on_wanted(wanted);
    e.on_retry(|| {
        ST.with(|st| st.borrow_mut().asked.clear());
        wanted();
    });
    e.on_link(|l| on_link(&l));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_skip_trailing_punctuation_and_times_stay_links() {
        let (md, links) = markdown("See https://example.com/a(b). At 1:05\n\nbye", 120.0);
        assert_eq!(links, ["https://example.com/a(b"]);
        assert!(md.contains("](u0)"));
        assert!(md.contains("](t65)"));
        assert_eq!(md.matches("\\\n").count(), 2);
        assert_eq!(find_link("http:// x"), None);
    }

    #[test]
    fn an_episode_still_loading_keeps_its_place() {
        let t = json!({ "id": "UDbz0Q4SIKU", "show": "MPSP" });
        SPOTS.with(|s| *s.borrow_mut() = json!({ "UDbz0Q4SIKU": [1200.0, 7371.0, "MPSP"] }).as_object().cloned());
        progress(&t, 0.0, 7371.0, false);
        assert_eq!(start("UDbz0Q4SIKU"), 1200.0);
        let (id, _, back) = PLAYING.with(|p| p.borrow().clone());
        assert!(id == "UDbz0Q4SIKU" && !back, "powrót czeka na dźwięk");
    }

    #[test]
    fn a_long_song_heard_before_is_not_an_episode() {
        let saved = json!({ "mix": [600.0, 1500.0, ""], "ep": [600.0, 1500.0, "MPSP"], "lone": [0.0, 0.0, "?"] });
        SPOTS.with(|s| *s.borrow_mut() = saved.as_object().cloned());
        assert_eq!(["mix", "ep", "lone"].map(|id| is_episode(&json!({ "id": id }))), [false, true, true]);
        assert_eq!(start("mix"), 600.0);
        let shows = [json!({ "show": "" }), json!({ "show": "MPSP" }), json!({})];
        assert_eq!(shows.each_ref().map(show_of), [Some("?"), Some("MPSP"), None]);
    }

    #[test]
    fn a_note_without_an_author_starts_with_text() {
        SPOTS.with(|s| *s.borrow_mut() = Some(Default::default()));
        let t = |artist: &str| json!({ "id": "", "show": "", "artist": artist, "note": "Dec 1 • 3 hr" });
        assert_eq!(note(&t("Ann"), false), " • Dec 1 • 3 hr");
        assert_eq!(note(&t(""), false), "Dec 1 • 3 hr");
    }
}
