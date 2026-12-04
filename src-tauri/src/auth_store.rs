use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::webview::Cookie;
use tauri::{AppHandle, Manager, WebviewWindow};

static LOGIN_POPUP_SYNC_READY: AtomicBool = AtomicBool::new(false);
// ostatnia sesja z logowania, importu albo pliku; słoik webview jej nie dostaje, więc nic jej nie rotuje
static SESSION: Mutex<Vec<StoredCookie>> = Mutex::new(Vec::new());

fn adopt(cookies: Vec<StoredCookie>) {
    crate::ytm_api::replace_cookie_cache(stored_to_header(&cookies));
    *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = cookies;
}

fn session() -> Vec<StoredCookie> {
    SESSION.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn set_login_popup_sync_ready(ready: bool) {
    LOGIN_POPUP_SYNC_READY.store(ready, Ordering::SeqCst);
}

// mini-player i okna tekstu nie potrzebują sesji ani serwerów; błąd XSS w nich nie sięgnie dalej
pub(crate) fn main_window_only(webview: &tauri::Webview) -> Result<(), String> {
    if webview.label() == "main" {
        Ok(())
    } else {
        Err("main window only".into())
    }
}

const AUTH_URLS: &[&str] = &[
    "https://music.youtube.com/",
    "https://www.youtube.com/",
    "https://youtube.com/",
    "https://accounts.google.com/",
    "https://www.google.com/",
    "https://google.com/",
];

#[derive(Serialize, Deserialize, Clone)]
struct StoredCookie {
    name: String,
    value: String,
    domain: Option<String>,
    path: Option<String>,
    secure: bool,
    http_only: bool,
}

fn session_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("ytm_session.json"))
}

fn legacy_session_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let local = std::env::var("LOCALAPPDATA").ok()?;
        let p = PathBuf::from(local)
            .join("com.zenithplayer.app")
            .join("ytm_session.json");
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn cookie_key(c: &Cookie<'_>) -> String {
    format!("{}@{}", c.name(), c.domain().unwrap_or_default())
}

fn cookie_to_stored(c: &Cookie<'_>) -> StoredCookie {
    StoredCookie {
        name: c.name().to_string(),
        value: c.value().to_string(),
        domain: c.domain().map(|s| s.to_string()),
        path: c.path().map(|s| s.to_string()),
        secure: c.secure().unwrap_or(false),
        http_only: c.http_only().unwrap_or(false),
    }
}

fn collect_cookies_for_webview(wv: &WebviewWindow) -> Vec<StoredCookie> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push_cookie = |c: Cookie<'_>| {
        let key = cookie_key(&c);
        if seen.insert(key) {
            out.push(cookie_to_stored(&c));
        }
    };
    let mut full_jar = false;
    if let Ok(all) = wv.cookies() {
        full_jar = !all.is_empty();
        for c in all {
            push_cookie(c);
        }
    }
    for url_str in AUTH_URLS.iter().filter(|_| !full_jar) {
        let Ok(url) = url_str.parse::<tauri::Url>() else {
            continue;
        };
        let Ok(cookies) = wv.cookies_for_url(url) else {
            continue;
        };
        for c in cookies {
            push_cookie(c);
        }
    }
    out
}

fn collect_all_cookies(app: &AppHandle) -> Vec<StoredCookie> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (label, wv) in app.webview_windows() {
        if label == crate::potoken::LABEL {
            continue;
        }
        for stored in collect_cookies_for_webview(&wv) {
            let key = format!("{}@{}", stored.name, stored.domain.as_deref().unwrap_or(""));
            if seen.insert(key) {
                out.push(stored);
            }
        }
    }
    out
}

fn collect_login_popup_cookies(app: &AppHandle) -> Vec<StoredCookie> {
    let Some(login) = app.get_webview_window("google-login") else {
        return Vec::new();
    };
    let mut out = collect_cookies_for_webview(&login);
    if let Ok(current) = login.url() {
        if let Ok(cookies) = login.cookies_for_url(current) {
            let mut seen: HashSet<String> = out
                .iter()
                .map(|c| format!("{}@{}", c.name, c.domain.as_deref().unwrap_or("")))
                .collect();
            for c in cookies {
                let key = cookie_key(&c);
                if seen.insert(key) {
                    out.push(cookie_to_stored(&c));
                }
            }
        }
    }
    out
}

fn is_session_cookie(c: &StoredCookie) -> bool {
    let d = c
        .domain
        .as_deref()
        .unwrap_or("")
        .trim_start_matches('.')
        .to_ascii_lowercase();
    if d.is_empty() {
        return !c.name.starts_with("_ga") && c.name != "_gid" && c.name != "NID";
    }
    d.contains("google") || d.contains("youtube") || d.contains("gstatic")
}

fn stored_to_header(stored: &[StoredCookie]) -> String {
    let triples: Vec<(&str, &str, &str)> = stored
        .iter()
        .filter(|c| is_session_cookie(c))
        .map(|c| {
            (
                c.name.as_str(),
                c.value.as_str(),
                c.domain.as_deref().unwrap_or(""),
            )
        })
        .collect();
    crate::ytm_api::music_cookie_header(&triples)
}

fn is_youtube_domain(domain: Option<&str>) -> bool {
    let d = domain
        .unwrap_or("")
        .trim_start_matches('.')
        .to_ascii_lowercase();
    d == "youtube.com" || d.ends_with(".youtube.com")
}

fn has_auth_marker(cookies: &[StoredCookie]) -> bool {
    cookies.iter().any(|c| {
        is_youtube_domain(c.domain.as_deref())
            && matches!(
                c.name.as_str(),
                "SAPISID" | "__Secure-3PAPISID" | "__Secure-1PAPISID"
            )
    })
}

pub fn with_webview_on_main<T, F>(app: &AppHandle, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&AppHandle) -> Result<T, String> + Send + 'static,
{
    let app = app.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let app_main = app.clone();
    app.run_on_main_thread(move || {
        let result = f(&app_main);
        let _ = tx.send(result);
    })
    .map_err(|e| e.to_string())?;
    rx.recv_timeout(std::time::Duration::from_secs(8))
        .map_err(|_| "webview cookie op timed out".to_string())?
}

pub fn capture_login_session(app: &AppHandle) -> Result<bool, String> {
    let Some(login) = app.get_webview_window("google-login") else {
        return Ok(false);
    };
    if !login
        .url()
        .map(|u| crate::login_nav::is_finish_page(&u))
        .unwrap_or(false)
    {
        return Ok(false);
    }
    if !LOGIN_POPUP_SYNC_READY.load(Ordering::SeqCst) {
        return Ok(false);
    }
    let all = collect_login_popup_cookies(app);
    let total = all.len();
    let cookies: Vec<StoredCookie> = all.into_iter().filter(is_session_cookie).collect();
    let marker = has_auth_marker(&cookies);
    crate::diag::log(format!(
        "[zenith] login capture: {total} cookies, {} google/youtube, auth marker: {marker}",
        cookies.len()
    ));
    if cookies.is_empty() || !marker {
        return Ok(false);
    }
    adopt(cookies);
    Ok(true)
}

// ciasteczka z profilu przeglądarki idą tą samą drogą co przechwycone z okna logowania
pub fn import_cookies(raw: Vec<crate::browser_cookies::RawCookie>) -> Result<bool, String> {
    let cookies: Vec<StoredCookie> = raw
        .into_iter()
        .map(|c| StoredCookie {
            name: c.name,
            value: c.value,
            domain: Some(c.host),
            path: Some(c.path),
            secure: c.secure,
            http_only: c.http_only,
        })
        .filter(is_session_cookie)
        .collect();
    if !has_auth_marker(&cookies) {
        return Err("no_google".into());
    }
    adopt(cookies);
    Ok(true)
}

pub fn sync_auth_from_login_popup(app: &AppHandle) -> Result<bool, String> {
    capture_login_session(app)
}

#[tauri::command]
pub async fn capture_ytm_login_session(app: AppHandle) -> Result<bool, String> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        with_webview_on_main(&app2, |app| {
            if app.get_webview_window("google-login").is_none() {
                return Ok(false);
            }
            set_login_popup_sync_ready(true);
            capture_login_session(app)
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn sync_ytm_auth_to_main(app: AppHandle) -> Result<bool, String> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        with_webview_on_main(&app2, |app| {
            if app.get_webview_window("google-login").is_some() {
                return sync_auth_from_login_popup(app);
            }
            Ok(has_auth_marker(&session()))
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn persist_ytm_session(app: AppHandle, webview: tauri::Webview) -> Result<(), String> {
    main_window_only(&webview)?;
    let cookies = session();
    if !has_auth_marker(&cookies) {
        return Err("no auth cookies to save".into());
    }
    let path = session_path(&app)?;
    let json = serde_json::to_string(&cookies).map_err(|e| e.to_string())?;
    crate::secret_store::write_session(&path, &json)
}

/// Do 4.10 sesja leżała w słoiku głównego okna, gdzie okno tokenów PO ją rotowało; najnowsza kopia
/// przechodzi raz do pliku i znika ze słoika.
async fn take_session_from_webview(app: &AppHandle) -> Result<Vec<StoredCookie>, String> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        with_webview_on_main(&app2, |app| {
            let live: Vec<StoredCookie> = collect_all_cookies(app)
                .into_iter()
                .filter(is_session_cookie)
                .collect();
            if !live.is_empty() {
                wipe_webview_auth_cookies(app);
            }
            Ok(live)
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn restore_ytm_session(app: AppHandle, webview: tauri::Webview) -> Result<bool, String> {
    main_window_only(&webview)?;
    let path = session_path(&app)?;
    let live = take_session_from_webview(&app).await?;
    if has_auth_marker(&live) {
        if let Ok(json) = serde_json::to_string(&live) {
            let _ = crate::secret_store::write_session(&path, &json);
        }
        adopt(live);
        return Ok(true);
    }
    let load_path = if path.exists() {
        path.clone()
    } else {
        legacy_session_path().unwrap_or_else(|| path.clone())
    };
    if !load_path.exists() {
        return Ok(false);
    }
    let parsed = crate::secret_store::read_session(&load_path).and_then(|(raw, legacy)| {
        serde_json::from_str::<Vec<StoredCookie>>(&raw)
            .map(|c| (c, legacy))
            .map_err(|e| e.to_string())
    });
    let (cookies, was_legacy) = match parsed {
        Ok(v) => v,
        Err(_) => {
            // plik zablokowany chwilowo (np. przez antywirusa) nie może wylogować; kasujemy tylko zepsuty
            if fs::read(&load_path).is_ok() {
                let _ = fs::remove_file(&load_path);
            }
            return Ok(false);
        }
    };
    if cookies.is_empty() || !has_auth_marker(&cookies) {
        return Ok(false);
    }
    if was_legacy || load_path != path {
        let json = serde_json::to_string(&cookies).map_err(|e| e.to_string())?;
        crate::secret_store::write_session(&path, &json)?;
        if load_path != path {
            let _ = fs::remove_file(&load_path);
        }
    }
    adopt(cookies);
    Ok(true)
}

// bez „zapamiętaj” sesja żyje tylko w pamięci, więc i stara kopia ze słoika (sprzed 4.11) znika
#[tauri::command]
pub async fn clear_ytm_session_store(app: AppHandle) -> Result<(), String> {
    take_session_from_webview(&app).await?;
    let path = session_path(&app)?;
    if path.exists() {
        fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    forget_session();
    Ok(())
}

pub fn forget_session() {
    SESSION.lock().unwrap_or_else(|e| e.into_inner()).clear();
    crate::ytm_api::clear_cookie_cache();
}

#[tauri::command]
pub fn forget_ytm_session_file(app: AppHandle) -> Result<(), String> {
    let path = session_path(&app)?;
    if path.exists() {
        fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn wipe_webview_auth_cookies(app: &AppHandle) {
    for (_, wv) in app.webview_windows() {
        if let Ok(all) = wv.cookies() {
            for cookie in all {
                let stored = cookie_to_stored(&cookie);
                if is_session_cookie(&stored) {
                    let _ = wv.delete_cookie(cookie);
                }
            }
        }
        for url_str in AUTH_URLS {
            let Ok(url) = url_str.parse::<tauri::Url>() else {
                continue;
            };
            let Ok(cookies) = wv.cookies_for_url(url) else {
                continue;
            };
            for cookie in cookies {
                let _ = wv.delete_cookie(cookie);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cv(name: &str, value: &str, domain: &str) -> StoredCookie {
        StoredCookie {
            name: name.into(),
            value: value.into(),
            domain: Some(domain.into()),
            path: Some("/".into()),
            secure: true,
            http_only: false,
        }
    }

    fn c(name: &str, domain: &str) -> StoredCookie {
        cv(name, "x", domain)
    }

    #[test]
    fn google_only_sapisid_is_not_a_youtube_login() {
        let google = vec![c("SAPISID", ".google.com"), c("SID", ".google.com")];
        assert!(!has_auth_marker(&google));
        let mut both = google.clone();
        both.push(c("SAPISID", ".youtube.com"));
        assert!(has_auth_marker(&both));
        assert!(has_auth_marker(&[c(
            "__Secure-3PAPISID",
            "music.youtube.com"
        )]));
        assert!(!has_auth_marker(&[c("SAPISID", ".notyoutube.com")]));
    }

    #[test]
    fn header_prefers_youtube_sapisid_over_google() {
        let cookies = vec![
            cv("SAPISID", "google", ".google.com"),
            cv("SAPISID", "yt", ".youtube.com"),
            cv("__Secure-3PSID", "psid", ".youtube.com"),
            cv("_ga", "x", ".example.com"),
        ];
        let h = stored_to_header(&cookies);
        assert_eq!(h, "SAPISID=yt; __Secure-3PSID=psid");
        assert!(!h.contains("google"));
    }

    #[test]
    fn auth_marker_needs_sapisid() {
        assert!(!has_auth_marker(&[c("SID", ".google.com")]));
        assert!(has_auth_marker(&[c("__Secure-3PAPISID", ".youtube.com")]));
    }

    #[test]
    fn session_cookie_filter() {
        assert!(is_session_cookie(&c("SID", ".google.com")));
        assert!(is_session_cookie(&c("SID", ".google.pl")));
        assert!(is_session_cookie(&c("LOGIN_INFO", ".youtube.com")));
        assert!(!is_session_cookie(&c("x", ".example.com")));
    }
}
