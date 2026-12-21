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
// sesja została w słoiku okna, bo zapis przy starcie padł; po pierwszym udanym zapisie musi zniknąć,
// inaczej przy następnym starcie przykryłaby nowszą sesję z pliku
static JAR_KEPT: AtomicBool = AtomicBool::new(false);

/// W czyim imieniu idą podpisane zapytania: które konto Google z ciasteczek i który jego kanał.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Identity {
    pub auth_user: u8,
    /// Puste przy głównym kanale konta.
    pub page_id: String,
    /// Do tokenu PO; strona YouTube Music podałaby id głównego kanału, nie wybranego.
    pub sync_id: String,
}

impl Identity {
    pub fn headers(&self) -> Vec<(&'static str, String)> {
        let mut h = vec![("X-Goog-AuthUser", self.auth_user.to_string())];
        if !self.page_id.is_empty() {
            h.push(("X-Goog-PageId", self.page_id.clone()));
        }
        h
    }

    fn valid(&self) -> bool {
        let plain = |s: &str| s.len() < 100 && s.bytes().all(|b| b.is_ascii_alphanumeric());
        self.auth_user < 10 && plain(&self.page_id) && plain(&self.sync_id)
    }
}

static IDENTITY: Mutex<Identity> = Mutex::new(Identity {
    auth_user: 0,
    page_id: String::new(),
    sync_id: String::new(),
});

pub fn identity() -> Identity {
    IDENTITY.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn act_as(who: Identity) {
    *IDENTITY.lock().unwrap_or_else(|e| e.into_inner()) = who;
}

fn adopt(cookies: Vec<StoredCookie>, who: Identity) {
    act_as(who);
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

fn session_path() -> Result<PathBuf, String> {
    let dir = crate::host::data_dir().map_err(|e| e.to_string())?;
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

pub fn is_auth_marker(domain: Option<&str>, name: &str) -> bool {
    is_youtube_domain(domain)
        && matches!(name, "SAPISID" | "__Secure-3PAPISID" | "__Secure-1PAPISID")
}

fn has_auth_marker(cookies: &[StoredCookie]) -> bool {
    cookies
        .iter()
        .any(|c| is_auth_marker(c.domain.as_deref(), &c.name))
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
    adopt(cookies, Identity::default());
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
    adopt(cookies, Identity::default());
    Ok(true)
}

pub fn sync_auth_from_login_popup(app: &AppHandle) -> Result<bool, String> {
    capture_login_session(app)
}

#[tauri::command]
pub async fn capture_ytm_login_session(app: AppHandle) -> Result<bool, String> {
    let app2 = app.clone();
    crate::rt::spawn_blocking(move || {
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
    crate::rt::spawn_blocking(move || {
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
    persist_native()?;
    if JAR_KEPT.swap(false, Ordering::SeqCst) {
        let app2 = app.clone();
        let _ = crate::rt::spawn_blocking(move || {
            with_webview_on_main(&app2, |app| {
                wipe_webview_auth_cookies(app);
                Ok(())
            })
        })
        .await;
    }
    Ok(())
}

/// Zapis bieżącej sesji do pliku (persist_ytm_session bez słoika WebView).
pub fn persist_native() -> Result<(), String> {
    let cookies = session();
    if !has_auth_marker(&cookies) {
        return Err("no auth cookies to save".into());
    }
    let path = session_path()?;
    let json = serde_json::to_string(&cookies).map_err(|e| e.to_string())?;
    if let Err(e) = crate::secret_store::write_session(&path, &json) {
        // plik nadal trzyma tę samą sesję (np. ponowny zapis przy starcie), więc restart nic nie straci
        let same = crate::secret_store::read_session(&path).is_ok_and(|(raw, _)| raw == json);
        if !same {
            return Err(e);
        }
        crate::diag::warn(format!(
            "[zenith] session file not rewritten, it is unchanged: {e}"
        ));
    }
    Ok(())
}

/// Do 4.10 sesja leżała w słoiku głównego okna, gdzie okno tokenów PO ją rotowało; najnowsza kopia
/// przechodzi raz do pliku i znika ze słoika.
async fn take_session_from_webview(
    app: &AppHandle,
    save_to: Option<&std::path::Path>,
) -> Result<Vec<StoredCookie>, String> {
    let app2 = app.clone();
    let save_to = save_to.map(|p| p.to_path_buf());
    crate::rt::spawn_blocking(move || {
        with_webview_on_main(&app2, move |app| {
            let live: Vec<StoredCookie> = collect_all_cookies(app)
                .into_iter()
                .filter(is_session_cookie)
                .collect();
            let Some(path) = save_to.filter(|_| has_auth_marker(&live)) else {
                if !live.is_empty() {
                    wipe_webview_auth_cookies(app);
                }
                return Ok(live);
            };
            // słoik czyścimy dopiero po zapisie, inaczej nieudany zapis wylogowałby po restarcie
            let saved = serde_json::to_string(&live)
                .map_err(|e| e.to_string())
                .and_then(|json| crate::secret_store::write_session(&path, &json));
            match saved {
                Ok(()) => wipe_webview_auth_cookies(app),
                Err(e) => {
                    JAR_KEPT.store(true, Ordering::SeqCst);
                    crate::diag::warn(format!(
                        "[zenith] saving the sign-in failed, it stays in the webview for now: {e}"
                    ));
                }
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
    let path = session_path()?;
    let live = take_session_from_webview(&app, Some(&path)).await?;
    if has_auth_marker(&live) {
        let who = saved_identity(&live);
        adopt(live, who);
        return Ok(true);
    }
    restore_from_file(&path)
}

/// restore_ytm_session bez WebView; bez „zapamiętaj logowanie” plik znika jak w clear_ytm_session_store.
pub fn restore_native(remember: bool) -> Result<bool, String> {
    let path = session_path()?;
    if !remember {
        if path.exists() {
            fs::remove_file(path).map_err(|e| e.to_string())?;
        }
        forget_session();
        return Ok(false);
    }
    restore_from_file(&path)
}

fn restore_from_file(path: &std::path::Path) -> Result<bool, String> {
    let path = path.to_path_buf();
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
        Err(e) if crate::secret_store::no_key(&e) => return Err(e),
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
        match crate::secret_store::write_session(&path, &json) {
            Ok(()) if load_path != path => {
                let _ = fs::remove_file(&load_path);
            }
            Ok(()) => {}
            // stary plik zostaje i przy następnym starcie przeniesie się znowu; teraz sesja i tak działa
            Err(e) => crate::diag::warn(format!("[zenith] moving the saved sign-in failed: {e}")),
        }
    }
    let who = saved_identity(&cookies);
    adopt(cookies, who);
    Ok(true)
}

// bez „zapamiętaj” sesja żyje tylko w pamięci, więc i stara kopia ze słoika (sprzed 4.11) znika
#[tauri::command]
pub async fn clear_ytm_session_store(app: AppHandle) -> Result<(), String> {
    take_session_from_webview(&app, None).await?;
    let path = session_path()?;
    if path.exists() {
        fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    forget_session();
    Ok(())
}

pub fn forget_session() {
    act_as(Identity::default());
    SESSION.lock().unwrap_or_else(|e| e.into_inner()).clear();
    crate::ytm_api::clear_cookie_cache();
}

#[tauri::command(async)]
pub fn forget_ytm_session_file() -> Result<(), String> {
    let path = session_path()?;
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

// zapamiętane konta Google; w pliku tylko przy „zapamiętaj logowanie”, inaczej do zamknięcia aplikacji
#[derive(Serialize, Deserialize, Clone)]
struct Account {
    id: String,
    name: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    avatar: String,
    cookies: Vec<StoredCookie>,
    #[serde(default)]
    who: Identity,
}

#[derive(Serialize, Deserialize, Default)]
struct Accounts {
    list: Vec<Account>,
    active: Option<String>,
}

static ACCOUNTS: Mutex<Option<Accounts>> = Mutex::new(None);

#[derive(Serialize)]
pub struct AccountInfo {
    pub id: String,
    pub name: String,
    pub email: String,
    pub avatar: String,
    pub active: bool,
}

fn accounts_path() -> Result<PathBuf, String> {
    let dir = crate::host::data_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("ytm_accounts.json"))
}

// nieudany odczyt nie trafia do pamięci, bo pusta lista zapisana przy następnym logowaniu skasowałaby konta
fn with_accounts<R>(f: impl FnOnce(&mut Accounts) -> R) -> Result<R, String> {
    let mut g = ACCOUNTS.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = Some(crate::secret_store::load_json(&accounts_path()?)?.unwrap_or_default());
    }
    let acc = g.as_mut().ok_or("accounts not loaded")?;
    Ok(f(acc))
}

fn save_accounts(acc: &Accounts, persist: bool) -> Result<(), String> {
    let path = accounts_path()?;
    if !persist || acc.list.is_empty() {
        if path.exists() {
            fs::remove_file(path).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    let json = serde_json::to_string(acc).map_err(|e| e.to_string())?;
    crate::secret_store::write_session(&path, &json)
}

fn sapisid(cookies: &[StoredCookie]) -> Option<&str> {
    cookies
        .iter()
        .find(|c| c.name == "SAPISID" || c.name == "__Secure-3PAPISID")
        .map(|c| c.value.as_str())
}

/// To samo logowanie Google (kanały mają w nim różne e-maile), potem ten sam e-mail, a bez e-maila nazwa.
fn same_account(
    list: &[Account],
    name: &str,
    email: &str,
    cookies: &[StoredCookie],
) -> Option<usize> {
    let find = |f: &dyn Fn(&Account) -> bool| list.iter().position(f);
    let login = sapisid(cookies);
    find(&|a| login.is_some() && sapisid(&a.cookies) == login)
        .or_else(|| find(&|a| !email.is_empty() && a.email.eq_ignore_ascii_case(email)))
        .or_else(|| find(&|a| email.is_empty() && a.email.is_empty() && a.name == name))
}

fn saved_identity(cookies: &[StoredCookie]) -> Identity {
    with_accounts(|acc| identity_in(acc, cookies)).unwrap_or_default()
}

// numer konta Google pasuje tylko do ciasteczek, z którymi go wybrano
fn identity_in(acc: &Accounts, cookies: &[StoredCookie]) -> Identity {
    acc.list
        .iter()
        .find(|a| acc.active.as_deref() == Some(&a.id) && sapisid(&a.cookies) == sapisid(cookies))
        .map(|a| a.who.clone())
        .unwrap_or_default()
}

fn remember_in(
    acc: &mut Accounts,
    name: &str,
    email: &str,
    avatar: &str,
    cookies: Vec<StoredCookie>,
    who: Identity,
) -> String {
    let id = match same_account(&acc.list, name, email, &cookies) {
        Some(i) => {
            let a = &mut acc.list[i];
            a.name = name.into();
            a.email = email.into();
            a.avatar = avatar.into();
            a.cookies = cookies;
            a.who = who;
            a.id.clone()
        }
        None => {
            let id = crate::remote::random_hex(8)
                .unwrap_or_else(|| format!("{:x}-{}", crate::now_secs(), acc.list.len()));
            acc.list.push(Account {
                id: id.clone(),
                name: name.into(),
                email: email.into(),
                avatar: avatar.into(),
                cookies,
                who,
            });
            id
        }
    };
    acc.active = Some(id.clone());
    id
}

fn infos(acc: &Accounts) -> Vec<AccountInfo> {
    acc.list
        .iter()
        .map(|a| AccountInfo {
            id: a.id.clone(),
            name: a.name.clone(),
            email: a.email.clone(),
            avatar: a.avatar.clone(),
            active: acc.active.as_deref() == Some(a.id.as_str()),
        })
        .collect()
}

#[tauri::command(async)]
pub fn accounts_list(webview: tauri::Webview) -> Result<Vec<AccountInfo>, String> {
    main_window_only(&webview)?;
    with_accounts(|acc| infos(acc))
}

pub fn accounts_native() -> Vec<AccountInfo> {
    with_accounts(|acc| infos(acc)).unwrap_or_default()
}

/// Zapisuje bieżącą sesję pod kontem z profilu; wołane po każdym wczytaniu profilu.
#[tauri::command(async)]
pub fn accounts_remember(
    webview: tauri::Webview,
    name: String,
    email: String,
    avatar: String,
    persist: bool,
) -> Result<String, String> {
    main_window_only(&webview)?;
    remember_native(&name, &email, &avatar, persist)
}

pub fn remember_native(
    name: &str,
    email: &str,
    avatar: &str,
    persist: bool,
) -> Result<String, String> {
    let cookies = session();
    if !has_auth_marker(&cookies) || name.trim().is_empty() {
        return Err("not signed in".into());
    }
    with_accounts(|acc| {
        let who = identity();
        let id = remember_in(acc, name.trim(), email.trim(), avatar.trim(), cookies, who);
        save_accounts(acc, persist).map(|()| id)
    })?
}

#[tauri::command(async)]
pub fn accounts_switch(
    app: AppHandle,
    webview: tauri::Webview,
    id: String,
    persist: bool,
) -> Result<(), String> {
    main_window_only(&webview)?;
    switch_native(&id, persist)?;
    // nieudane czyszczenie słoika nie cofa przełączenia; spróbuje go następny zapis sesji
    let wipe = |app: &AppHandle| {
        wipe_webview_auth_cookies(app);
        Ok(())
    };
    if persist
        && JAR_KEPT.swap(false, Ordering::SeqCst)
        && with_webview_on_main(&app, wipe).is_err()
    {
        JAR_KEPT.store(true, Ordering::SeqCst);
    }
    Ok(())
}

pub fn switch_native(id: &str, persist: bool) -> Result<(), String> {
    let (cookies, who) = with_accounts(|acc| {
        let a = acc.list.iter().find(|a| a.id == id)?;
        let found = (a.cookies.clone(), a.who.clone());
        acc.active = Some(id.to_string());
        Some(found)
    })?
    .ok_or("unknown account")?;
    if !has_auth_marker(&cookies) {
        return Err("no auth cookies".into());
    }
    adopt(cookies.clone(), who);
    let path = session_path()?;
    if persist {
        let json = serde_json::to_string(&cookies).map_err(|e| e.to_string())?;
        crate::secret_store::write_session(&path, &json)?;
    }
    with_accounts(|acc| save_accounts(acc, persist))?
}

/// Kanał albo drugie konto Google z tych samych ciasteczek.
#[tauri::command(async)]
pub fn accounts_use_channel(
    webview: tauri::Webview,
    channel: Identity,
    persist: bool,
) -> Result<(), String> {
    main_window_only(&webview)?;
    use_channel_native(channel, persist)
}

pub fn use_channel_native(channel: Identity, persist: bool) -> Result<(), String> {
    if !channel.valid() {
        return Err("bad channel".into());
    }
    act_as(channel.clone());
    with_accounts(|acc| {
        let active = acc.active.clone();
        if let Some(a) = acc.list.iter_mut().find(|a| Some(&a.id) == active.as_ref()) {
            a.who = channel;
        }
        save_accounts(acc, persist)
    })?
}

/// Usuwa konto z listy; sesja bieżąca zostaje, wylogowanie to osobny krok.
#[tauri::command(async)]
pub fn accounts_forget(webview: tauri::Webview, id: String, persist: bool) -> Result<(), String> {
    main_window_only(&webview)?;
    forget_native(&id, persist)
}

pub fn forget_native(id: &str, persist: bool) -> Result<(), String> {
    with_accounts(|acc| {
        acc.list.retain(|a| a.id != id);
        if acc.active.as_deref() == Some(id) {
            acc.active = None;
        }
        save_accounts(acc, persist)
    })?
}

#[cfg(test)]
mod account_tests {
    use super::*;

    fn cookie(v: &str) -> Vec<StoredCookie> {
        vec![StoredCookie {
            name: "SAPISID".into(),
            value: v.into(),
            domain: Some(".youtube.com".into()),
            path: Some("/".into()),
            secure: true,
            http_only: false,
        }]
    }

    #[test]
    fn remembering_updates_the_same_account_and_adds_others() {
        let mut acc = Accounts::default();
        let a = remember_in(
            &mut acc,
            "Ala",
            "ala@example.com",
            "",
            cookie("1"),
            Identity::default(),
        );
        let again = remember_in(
            &mut acc,
            "Ala K.",
            "ALA@example.com",
            "pic",
            cookie("2"),
            Identity::default(),
        );
        assert_eq!(a, again);
        assert_eq!(acc.list.len(), 1);
        assert_eq!(acc.list[0].name, "Ala K.");
        assert_eq!(sapisid(&acc.list[0].cookies), Some("2"));
        let b = remember_in(
            &mut acc,
            "Bob",
            "bob@example.com",
            "",
            cookie("3"),
            Identity::default(),
        );
        assert_ne!(a, b);
        assert_eq!(acc.active.as_deref(), Some(b.as_str()));
        // ta sama sesja bez e-maila w profilu to nadal to samo konto
        assert_eq!(
            remember_in(&mut acc, "Bob", "", "", cookie("3"), Identity::default()),
            b
        );
        let shown = infos(&acc);
        assert_eq!(shown.iter().filter(|i| i.active).count(), 1);
        assert_eq!(shown.len(), 2);
    }

    #[test]
    fn a_picked_channel_stays_with_its_sign_in() {
        let mut acc = Accounts::default();
        let main = remember_in(
            &mut acc,
            "Ala",
            "ala@example.com",
            "",
            cookie("1"),
            Identity::default(),
        );
        let other = remember_in(
            &mut acc,
            "Bob",
            "bob@example.com",
            "",
            cookie("2"),
            Identity::default(),
        );
        // Bob jest też drugim kontem Google w ciasteczkach Ali, a kanał marki nie ma e-maila
        for (name, email, auth_user, page) in
            [("Bob", "bob@example.com", 1, ""), ("Band", "", 0, "10203")]
        {
            let who = Identity {
                auth_user,
                page_id: page.into(),
                ..Default::default()
            };
            let id = remember_in(&mut acc, name, email, "", cookie("1"), who.clone());
            assert_eq!(id, main);
            assert_eq!(acc.list.len(), 2);
            assert_eq!(identity_in(&acc, &cookie("1")), who);
            assert_eq!(identity_in(&acc, &cookie("2")), Identity::default());
        }
        assert_eq!(acc.list[1].id, other);
        assert_eq!(acc.list[1].name, "Bob");
        let saved = serde_json::to_string(&acc).unwrap();
        let back: Accounts = serde_json::from_str(&saved).unwrap();
        assert_eq!(identity_in(&back, &cookie("1")).page_id, "10203");
        // zapis sprzed wyboru kanału
        let old: Account = serde_json::from_str(r#"{"id":"a","name":"Ala","cookies":[]}"#).unwrap();
        assert_eq!(old.who, Identity::default());
    }

    #[test]
    fn only_plain_ids_go_into_the_headers() {
        let who = |auth_user, page: &str| Identity {
            auth_user,
            page_id: page.into(),
            ..Default::default()
        };
        assert_eq!(who(0, "").headers(), [("X-Goog-AuthUser", "0".to_string())]);
        assert_eq!(
            who(2, "10203").headers()[1],
            ("X-Goog-PageId", "10203".to_string())
        );
        assert!(who(1, "10203").valid());
        assert!(!who(0, "1\r\nCookie: a").valid());
        assert!(!who(10, "").valid());
    }
}

/// Wylogowanie okna natywnego jak signOut: bieżące konto znika z listy, sesja z pamięci i pliku,
/// a profil okna logowania z dysku, żeby następne logowanie nie wpuściło od razu tego samego konta.
pub fn logout_native(persist: bool) {
    let active = accounts_native().into_iter().find(|a| a.active);
    if let Some(a) = active {
        let _ = forget_native(&a.id, persist);
    }
    forget_session();
    let _ = forget_ytm_session_file();
    if let Ok(dir) = crate::host::data_dir() {
        let _ = fs::remove_dir_all(dir.join(LOGIN_PROFILE_DIR));
    }
}

/// Katalog profilu okna logowania (dane WebView) w katalogu danych.
pub const LOGIN_PROFILE_DIR: &str = "webview-google-login";
