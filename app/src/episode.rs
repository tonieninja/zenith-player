// Opis odcinka w „Co gra”: EpisodeAbout.tsx z TimedText (czasy przewijają) i linkami do przeglądarki.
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

/// isEpisode: odcinek niesie nazwę audycji w polu `show`.
fn is_episode(t: &Value) -> bool {
    t.get("show").is_some_and(|s| !s.is_null())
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
        let res = innertube::episode_about_native(id).await;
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
                    zp::diag::warn(format!("[native] episode about: {e}"));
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

/// `white-space: pre-line` z TimedText; adres to link „u<numer>”, bo w markdownie celu nie da się bezpiecznie zapisać.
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
}
