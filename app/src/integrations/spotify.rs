use crate::notifications::toast::{self, Tone};
use crate::ui::{AppWindow, SetRow};
use serde_json::Value;
use slint::ComponentHandle;
use std::cell::Cell;
use zenith_player_lib::{self as zp, spotify_api as api, spotify_catalog as catalog, spotify_source as source, spotify_source::Why};

const AT_ONCE: usize = 4;

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

pub fn ready(w: &AppWindow) -> bool {
    thread_local! {
        static ASKED: Cell<bool> = const { Cell::new(false) };
    }
    if let Some(r) = api::ready_now() {
        return r;
    }
    if !ASKED.replace(true) {
        let weak = w.as_weak();
        let task = zp::rt::spawn_blocking(api::can_read_library);
        let _ = slint::spawn_local(async move {
            let got = task.await;
            ASKED.set(api::ready_now().is_none());
            if let (Ok(true), Some(w)) = (got, weak.upgrade()) {
                changed(&w);
            }
        });
    }
    false
}

pub fn changed(w: &AppWindow) {
    crate::views::search_results::spotify_changed(w);
    crate::library::spotify_changed(w);
}

pub fn error(code: &str) -> Option<String> {
    let key = match code {
        "connect" => "spotifyHint",
        "forbidden" => "spotifyForbidden",
        "limit" => "spotifyLimit",
        _ => return None,
    };
    Some(tr(key))
}

pub fn is_track(t: &Value) -> bool {
    catalog::is_track(t["id"].as_str().unwrap_or(""))
}

pub fn settled(w: &AppWindow, tracks: Vec<Value>, then: impl FnOnce(&AppWindow, Vec<Value>) + 'static) {
    if !tracks.iter().any(is_track) {
        return then(w, tracks);
    }
    if tracks.len() > AT_ONCE {
        let text = tr("pmSpotifyFinding").replace("{done}", "0").replace("{total}", &tracks.len().to_string());
        toast::push(&text, Tone::Info);
    }
    let weak = w.as_weak();
    let task = zp::rt::spawn(find(tracks));
    let _ = slint::spawn_local(async move {
        let Ok(Ok((found, lost))) = task.await else {
            return toast::push(&tr("loadFailed"), Tone::Error);
        };
        if !lost.is_empty() {
            toast::push(&not_found(&lost), Tone::Error);
        }
        if let Some(w) = weak.upgrade().filter(|_| !found.is_empty()) {
            then(&w, found);
        }
    });
}

async fn find(tracks: Vec<Value>) -> Result<(Vec<Value>, Vec<String>), String> {
    let (mut found, mut lost) = (Vec::new(), Vec::new());
    for part in tracks.chunks(AT_ONCE) {
        let one = |t: Value| async move {
            match is_track(&t) {
                true => catalog::youtube(&t).await,
                false => Ok(Some(t)),
            }
        };
        let jobs: Vec<_> = part.iter().map(|t| zp::rt::spawn(one(t.clone()))).collect();
        for (t, job) in part.iter().zip(jobs) {
            match job.await.map_err(|e| e.to_string())?? {
                Some(t) => found.push(t),
                None => lost.push(t["title"].as_str().unwrap_or("").to_string()),
            }
        }
    }
    Ok((found, lost))
}

pub fn not_found(titles: &[String]) -> String {
    let more = titles.len().saturating_sub(3);
    let more = if more > 0 { format!(" +{more}") } else { String::new() };
    format!("{}: {}{more}", tr("pmSpotifyNotOnYtm"), titles[..titles.len().min(3)].join(", "))
}

pub const ID: &str = "spotify-play";

thread_local! {
    static WAITING: Cell<u32> = const { Cell::new(0) };
    static FAILED: Cell<Option<Why>> = const { Cell::new(None) };
}

pub fn fill(r: &mut SetRow) {
    r.kind = 1;
    r.on = source::on();
    let key = match FAILED.get().or_else(source::trouble) {
        _ if WAITING.get() > 0 => return r.note = tr("pmSpotifyWaiting").into(),
        Some(Why::Premium) => "spotifyPlayPremium",
        Some(Why::Login) => "spotifyPlayLogin",
        Some(Why::Refused) => "spotifyPlayRefused",
        Some(Why::Proxy) => "spotifyPlayProxy",
        Some(Why::Network) => "lyrReasonNetwork",
        Some(Why::Gone) | None => return,
    };
    (r.note, r.tone) = (tr(key).into(), 2);
}

pub fn toggle() {
    FAILED.set(None);
    if source::on() {
        return source::sign_out();
    }
    let ask = crate::library::Ask {
        title: tr("spotifyPlay"),
        text: tr("spotifyPlayRisk"),
        ok: tr("spotifyPlayOk"),
        danger: true,
        ..Default::default()
    };
    crate::library::ask_free(ask, |_, which| {
        if which == 1 {
            sign_in();
        }
    });
}

fn sign_in() {
    WAITING.set(WAITING.get() + 1);
    crate::settings::refresh();
    let task = zp::rt::spawn(source::sign_in(crate::settings::open_url));
    let _ = slint::spawn_local(async move {
        let got = task.await.unwrap_or(Err(Why::Network));
        WAITING.set(WAITING.get() - 1);
        match got {
            Ok(true) => toast::push(&tr("pmSpotifyConnected"), Tone::Success),
            Ok(false) => {}
            Err(why) => FAILED.set(Some(why)),
        }
        crate::settings::refresh();
    });
}
