// Panele Last.fm i ListenBrainz jak LastfmOptions.tsx, ListenbrainzOptions.tsx i OtherPlayers.tsx.
use crate::ui::SetRow;
use std::cell::RefCell;
use zenith_player_lib::{self as zp, prefs};

#[derive(Default)]
struct St {
    lfm_key: String,
    lfm_secret: String,
    lfm_error: String,
    lb_token: String,
    lb_api: String,
    lb_error: String,
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
}

const LFM: &str = "lastfm-scrobbler";
const LB: &str = "listenbrainz-scrobbler";

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn service_name(s: &str) -> &'static str {
    if s == "librefm" {
        "Libre.fm"
    } else {
        "Last.fm"
    }
}

fn network(raw: &str) -> bool {
    let l = raw.to_lowercase();
    ["timed out", "error sending request", "dns", "connect"]
        .iter()
        .any(|w| l.contains(w))
}

/// lastfmErrorText: kod błędu API na zdanie z tłumaczeń.
fn lfm_error(raw: &str) -> String {
    let code = raw
        .split("last.fm ")
        .nth(1)
        .map(|r| r.chars().take_while(char::is_ascii_digit).collect::<String>());
    let by_code = match code.as_deref() {
        Some("4") => Some("lfmErrAuth"),
        Some("9") => Some("lfmErrSession"),
        Some("10") => Some("lfmErrKey"),
        Some("13") => Some("lfmErrSecret"),
        Some("14") => Some("lfmErrNotApproved"),
        Some("15") => Some("lfmErrExpired"),
        Some("11" | "16") => Some("lfmErrOffline"),
        Some("29") => Some("lfmErrRate"),
        _ => None,
    };
    let key = by_code.or(if raw.contains("32 hex") {
        Some("lfmErrFormat")
    } else if raw.contains("set the API key first") {
        Some("lfmErrNoKey")
    } else if raw.contains("start the connection first") {
        Some("lfmErrNoPending")
    } else if raw.contains("not connected") {
        Some("lfmErrNotConnected")
    } else if network(raw) {
        Some("lfmErrNetwork")
    } else {
        None
    });
    key.map_or_else(|| format!("{} ({raw})", tr("lfmErrOther")), tr)
}

/// listenbrainzErrorText.
fn lb_error(raw: &str) -> String {
    let key = if raw.contains("listenbrainz 401") {
        Some("lbErrToken")
    } else if raw.contains("listenbrainz url") {
        Some("lbErrUrl")
    } else if raw.contains("listenbrainz 429") {
        Some("lbErrRate")
    } else if network(raw) {
        Some("lfmErrNetwork")
    } else {
        None
    };
    key.map_or_else(|| format!("{} ({raw})", tr("lfmErrOther")), tr)
}

fn row(entry: &str, id: &str) -> SetRow {
    SetRow {
        id: format!("{entry}:{id}").into(),
        sub: 1,
        ..SetRow::default()
    }
}

fn flag_row(entry: &str, id: &str, key: &str, name: &str, desc: &str) -> SetRow {
    SetRow {
        kind: 1,
        on: prefs::value(key).as_deref() == Some("1"),
        name: tr(name).into(),
        desc: if desc.is_empty() { String::new() } else { tr(desc) }.into(),
        ..row(entry, id)
    }
}

fn apps() -> serde_json::Map<String, serde_json::Value> {
    prefs::value(zp::SCROBBLE_APPS)
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

thread_local! {
    // lista z ostatniego rysowania: panel zmienia się tylko, gdy zmieni się ona
    static PLAYERS: RefCell<Vec<(String, String, String)>> = const { RefCell::new(Vec::new()) };
}

/// Program, nazwa i utwór każdego innego odtwarzacza w systemie.
fn playing() -> Vec<(String, String, String)> {
    let song = |p: &zp::OtherPlayer| {
        let parts = [p.artist.as_str(), p.title.as_str()].into_iter();
        parts.filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" – ")
    };
    zp::other_players()
        .into_iter()
        .map(|p| {
            let song = song(&p);
            (p.app, p.name, song)
        })
        .collect()
}

/// Inne odtwarzacze: wybrany program zostaje na liście także zamknięty, żeby dało się go wyłączyć.
fn others(entry: &'static str) -> Vec<SetRow> {
    if cfg!(target_os = "macos") {
        return Vec::new();
    }
    crate::settings::while_open(entry, 5000, || {
        let now = playing();
        if PLAYERS.with(|p| *p.borrow() != now) {
            crate::settings::refresh();
        }
    });
    let on = apps();
    let mut list: Vec<(String, String, String)> = on
        .iter()
        .map(|(app, name)| (app.clone(), name.as_str().unwrap_or(app).to_string(), String::new()))
        .collect();
    let now = playing();
    for (app, name, song) in now.clone() {
        match list.iter_mut().find(|x| x.0 == app) {
            Some(x) => (x.1, x.2) = (name, song),
            None => list.push((app, name, song)),
        }
    }
    PLAYERS.with(|p| *p.borrow_mut() = now);
    let mut rows = vec![SetRow {
        name: tr("scrobbleOthers").into(),
        desc: tr(if list.is_empty() {
            "scrobbleOthersEmpty"
        } else {
            "scrobbleOthersDesc"
        })
        .into(),
        ..row(entry, "others")
    }];
    rows.extend(list.into_iter().map(|(app, name, song)| SetRow {
        kind: 1,
        on: on.contains_key(&app),
        name: name.into(),
        desc: song.into(),
        ..row(entry, &format!("app={app}"))
    }));
    rows
}

fn note(entry: &str, id: &str, text: String) -> SetRow {
    SetRow {
        desc: text.into(),
        ..row(entry, id)
    }
}

fn failed(entry: &str, text: String) -> SetRow {
    SetRow {
        note: text.into(),
        tone: 2,
        ..row(entry, "error")
    }
}

fn lastfm() -> Vec<SetRow> {
    let st = zp::lastfm_status();
    let error = ST.with(|s| s.borrow().lfm_error.clone());
    let mut rows = Vec::new();
    if let Some(user) = st.user.as_deref() {
        let mut name = tr("lastfmConnectedAs").replace("{user}", user);
        if st.service == "librefm" {
            name.push_str(" · Libre.fm");
        }
        rows.push(SetRow {
            kind: 3,
            name: name.into(),
            button: tr("lastfmDisconnect").into(),
            ..row(LFM, "logout")
        });
        rows.push(flag_row(LFM, "main", "zenith_scrobble_main", "scrobbleMain", "scrobbleMainDesc"));
        rows.push(flag_row(LFM, "love", "zenith_lastfm_love", "lastfmLove", "lastfmLoveDesc"));
        rows.extend(others(LFM));
    } else {
        rows.push(SetRow {
            kind: 2,
            name: tr("lfmService").into(),
            value: service_name(st.service).into(),
            ..row(LFM, "service")
        });
        if !st.configured {
            let (key, secret) = ST.with(|s| {
                let s = s.borrow();
                (s.lfm_key.clone(), s.lfm_secret.clone())
            });
            rows.push(note(
                LFM,
                "hint",
                format!("{} last.fm/api/account/create", tr("lastfmKeysHint")),
            ));
            rows.push(SetRow {
                kind: 5,
                name: tr("lfmApiKey").into(),
                value: key.into(),
                ..row(LFM, "key")
            });
            rows.push(SetRow {
                kind: 5,
                name: tr("lfmSecret").into(),
                value: secret.into(),
                password: true,
                ..row(LFM, "secret")
            });
            rows.push(SetRow {
                kind: 3,
                button: tr("lastfmSave").into(),
                ..row(LFM, "save")
            });
        } else {
            let hint = if st.pending {
                "lastfmFinishHint"
            } else {
                "lastfmConnectHint"
            };
            rows.push(SetRow {
                kind: 3,
                name: tr(hint).replace("{service}", service_name(st.service)).into(),
                button: tr(if st.pending {
                    "lastfmFinish"
                } else {
                    "lastfmConnect"
                })
                .into(),
                ..row(LFM, "auth")
            });
        }
    }
    if !error.is_empty() {
        rows.push(failed(LFM, error));
    }
    rows
}

fn listenbrainz() -> Vec<SetRow> {
    let st = zp::listenbrainz_status();
    let error = ST.with(|s| s.borrow().lb_error.clone());
    let mut rows = Vec::new();
    // pusta nazwa to serwer bez kont (Maloja, Koito), też połączony
    if let Some(user) = st.user.as_deref() {
        let server = st.server.clone().unwrap_or_default();
        rows.push(SetRow {
            kind: 3,
            name: if user.is_empty() {
                tr("lbConnectedTo").replace("{server}", &server)
            } else {
                tr("lbConnectedAs").replace("{user}", user)
            }
            .into(),
            desc: if user.is_empty() { String::new() } else { server }.into(),
            button: tr("lastfmDisconnect").into(),
            ..row(LB, "logout")
        });
        rows.push(flag_row(LB, "main", "zenith_scrobble_main", "scrobbleMain", "scrobbleMainDesc"));
        rows.extend(others(LB));
    } else {
        let (token, api) = ST.with(|s| {
            let s = s.borrow();
            (s.lb_token.clone(), s.lb_api.clone())
        });
        rows.push(note(
            LB,
            "hint",
            format!("{} listenbrainz.org/settings", tr("lbTokenHint")),
        ));
        rows.push(SetRow {
            kind: 5,
            name: tr("lbToken").into(),
            value: token.into(),
            password: true,
            ..row(LB, "token")
        });
        rows.push(SetRow {
            kind: 5,
            name: tr("lbServer").into(),
            desc: tr("lbServerHint").into(),
            value: api.into(),
            button: "https://api.listenbrainz.org/1".into(),
            ..row(LB, "api")
        });
        rows.push(SetRow {
            kind: 3,
            button: tr("lastfmSave").into(),
            ..row(LB, "save")
        });
    }
    if !error.is_empty() {
        rows.push(failed(LB, error));
    }
    rows
}

pub fn rows(entry: &str) -> Option<Vec<SetRow>> {
    let mut rows = match entry {
        LFM => lastfm(),
        LB => listenbrainz(),
        _ => return None,
    };
    if let Some(r) = rows.first_mut() {
        r.first = true;
    }
    if let Some(r) = rows.last_mut() {
        r.last = true;
    }
    Some(rows)
}

pub fn has(entry: &str) -> bool {
    matches!(entry, LFM | LB)
}

/// Pola panelu; bez przerysowania, bo pole trzyma kursor.
pub fn text(id: &str, value: &str) -> bool {
    let v = value.to_string();
    ST.with(|s| {
        let mut s = s.borrow_mut();
        match id {
            "lastfm-scrobbler:key" => s.lfm_key = v,
            "lastfm-scrobbler:secret" => s.lfm_secret = v,
            "listenbrainz-scrobbler:token" => s.lb_token = v,
            "listenbrainz-scrobbler:api" => s.lb_api = v,
            _ => return false,
        }
        true
    })
}

fn done_lfm(r: Result<zp::LastfmStatus, String>) {
    ST.with(|s| s.borrow_mut().lfm_error = r.err().map(|e| lfm_error(&e)).unwrap_or_default());
    crate::sound::apply();
}

fn done_lb(r: Result<zp::ListenbrainzStatus, String>) {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        match r {
            Ok(_) => {
                s.lb_error.clear();
                s.lb_token.clear();
            }
            Err(e) => s.lb_error = lb_error(&e),
        }
    });
    crate::sound::apply();
}

/// Akcja panelu; `refresh` przerysowuje ustawienia po odpowiedzi z sieci.
pub fn press(id: &str, refresh: fn()) -> bool {
    match id {
        "lastfm-scrobbler:logout" => done_lfm(zp::lastfm_logout()),
        "lastfm-scrobbler:save" => {
            let (k, s) = ST.with(|s| {
                let s = s.borrow();
                (s.lfm_key.trim().to_string(), s.lfm_secret.trim().to_string())
            });
            done_lfm(zp::lastfm_set_keys(k, s));
        }
        "lastfm-scrobbler:auth" => {
            let pending = zp::lastfm_status().pending;
            zp::rt::spawn(async move {
                let r = if pending {
                    zp::lastfm_finish_auth().await
                } else {
                    match zp::lastfm_begin_auth().await {
                        Ok(url) => {
                            if let Err(e) = open::that_detached(&url) {
                                zp::diag::warn(format!("[native] last.fm: {e}"));
                            }
                            Ok(zp::lastfm_status())
                        }
                        Err(e) => Err(e),
                    }
                };
                let _ = slint::invoke_from_event_loop(move || {
                    done_lfm(r);
                    refresh();
                });
            });
            return false;
        }
        "listenbrainz-scrobbler:logout" => done_lb(zp::listenbrainz_logout()),
        "listenbrainz-scrobbler:save" => {
            let (token, api) = ST.with(|s| {
                let s = s.borrow();
                (s.lb_token.clone(), s.lb_api.trim().to_string())
            });
            if token.trim().is_empty() {
                return false;
            }
            zp::rt::spawn(async move {
                let api = (!api.is_empty()).then_some(api);
                let r = zp::listenbrainz_set_token(token, api).await;
                let _ = slint::invoke_from_event_loop(move || {
                    done_lb(r);
                    refresh();
                });
            });
            return false;
        }
        _ => return false,
    }
    true
}

/// Przełączniki panelu; true, gdy to był jeden z nich.
pub fn toggle(id: &str) -> bool {
    let Some((entry, opt)) = id.split_once(':') else {
        return false;
    };
    if !has(entry) {
        return false;
    }
    let flip = |key: &str| {
        let on = prefs::value(key).as_deref() == Some("1");
        prefs::put(key, if on { "0" } else { "1" });
    };
    match opt {
        "main" => flip("zenith_scrobble_main"),
        "love" => flip("zenith_lastfm_love"),
        _ => {
            let Some(app) = opt.strip_prefix("app=") else {
                return false;
            };
            let mut on = apps();
            if on.remove(app).is_none() {
                let name = zp::other_players()
                    .into_iter()
                    .find(|p| p.app == app)
                    .map_or(app.to_string(), |p| p.name);
                on.insert(app.to_string(), name.into());
            }
            prefs::put(zp::SCROBBLE_APPS, &serde_json::Value::Object(on).to_string());
            zp::watch_other_players();
        }
    }
    true
}

/// Lista „Serwis”: Last.fm albo Libre.fm.
pub fn select_of(id: &str) -> Option<(Vec<(String, String)>, String)> {
    (id == "lastfm-scrobbler:service").then(|| {
        (
            vec![
                ("lastfm".into(), "Last.fm".into()),
                ("librefm".into(), "Libre.fm".into()),
            ],
            zp::lastfm_status().service.to_string(),
        )
    })
}

pub fn choose(id: &str, value: &str) -> bool {
    if id != "lastfm-scrobbler:service" {
        return false;
    }
    if value != zp::lastfm_status().service {
        done_lfm(zp::lastfm_set_service(value.to_string()));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_fm_codes_map_to_texts() {
        assert!(!lfm_error("last.fm 4: invalid").contains("(last.fm"));
        assert!(lfm_error("weird").contains("(weird)"));
        assert!(network("error sending request for url"));
    }
}
