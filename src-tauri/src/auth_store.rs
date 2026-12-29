use cookie::Cookie;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

// ostatnia sesja z logowania, importu albo pliku; słoik webview jej nie dostaje, więc nic jej nie rotuje
static SESSION: Mutex<Vec<StoredCookie>> = Mutex::new(Vec::new());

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

/// Ciasteczka sesji z nowymi wartościami z `Set-Cookie`; drugie pole mówi, czy warto je od razu zapisać.
fn renewed(old: &[StoredCookie], lines: &[&str], now: i64) -> Option<(Vec<StoredCookie>, bool)> {
    let (mut all, mut changed, mut save) = (old.to_vec(), false, false);
    for line in lines {
        let Ok(c) = Cookie::parse(*line) else {
            continue;
        };
        let past = |c: &Cookie| {
            c.max_age().is_some_and(|a| a.whole_seconds() <= 0)
                || c.expires_datetime()
                    .is_some_and(|e| e.unix_timestamp() <= now)
        };
        // skasowanie pomijamy: o wylogowaniu i tak mówią odpowiedzi, a pomyłka Google odebrałaby konto
        if c.domain().map(|d| d.trim_start_matches('.')) != Some("youtube.com")
            || c.value().is_empty()
            || past(&c)
        {
            continue;
        }
        let stamp = ["SIDTS", "SIDRTS"].iter().any(|s| c.name().ends_with(s));
        let same =
            |o: &&mut StoredCookie| o.name == c.name() && is_youtube_domain(o.domain.as_deref());
        match all.iter_mut().find(same) {
            Some(o) if o.value == c.value() => continue,
            Some(o) => o.value = c.value().into(),
            None if stamp || c.name().ends_with("SIDCC") => all.push(cookie_to_stored(&c)),
            None => continue,
        }
        changed = true;
        // SIDCC zmienia się przy każdej odpowiedzi, a do odzyskania sesji po restarcie nie jest potrzebne
        save |= !c.name().ends_with("SIDCC");
    }
    changed.then_some((all, save))
}

/// Bierze z odpowiedzi Google nowe ciasteczka konta, z którym poszło zapytanie (`sent` to jego nagłówek).
pub fn take_in(sent: &str, headers: &reqwest::header::HeaderMap) {
    let lines: Vec<&str> = headers
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect();
    if lines.is_empty() {
        return;
    }
    let save = {
        let mut s = SESSION.lock().unwrap_or_else(|e| e.into_inner());
        // odpowiedź dla konta, które ktoś zdążył już zmienić, nadpisałaby nowe
        if sapisid(&s).is_none_or(|id| !sent.contains(&format!("={id}"))) {
            return;
        }
        let Some((all, save)) = renewed(&s, &lines, crate::now_secs() as i64) else {
            return;
        };
        crate::ytm_api::replace_cookie_cache(stored_to_header(&all));
        *s = all;
        save
    };
    if save && crate::prefs::value("zenith_remember_login").as_deref() != Some("0") {
        crate::rt::spawn_blocking(save_renewed);
    }
}

fn save_renewed() {
    let cookies = session();
    let done = persist_native().and_then(|()| {
        with_accounts(|acc| {
            let login = sapisid(&cookies).map(str::to_string);
            for a in acc
                .list
                .iter_mut()
                .filter(|a| sapisid(&a.cookies) == login.as_deref())
            {
                a.cookies.clone_from(&cookies);
            }
            save_accounts(acc, true)
        })?
    });
    if let Err(e) = done {
        crate::diag::warn(format!("[zenith] saving the renewed sign-in: {e}"));
    }
    // wylogowanie w trakcie zapisu skasowało plik wcześniej, niż powstał
    if session().is_empty() {
        let _ = forget_ytm_session_file();
    }
}

/// Prosi Google o świeże ciasteczka, jak otwarta karta YouTube; najwyżej raz na minutę.
pub async fn rotate() -> bool {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let sent = crate::ytm_api::resolve_cookies_public();
    let now = crate::now_secs();
    if crate::player::Auth::from_cookie_header(&sent).is_none()
        || now.saturating_sub(LAST.swap(now, Ordering::SeqCst)) < 60
    {
        return false;
    }
    const FROM: &str = "https://accounts.youtube.com";
    let Some(http) = crate::player::client(crate::login_nav::user_agent(), 15, false) else {
        return false;
    };
    let got = http
        .post(format!("{FROM}/RotateCookies"))
        .header("Origin", FROM)
        .header("Content-Type", "application/json")
        .header("Cookie", sent.as_str())
        .body(r#"[000,"-0000000000000000000"]"#)
        .send()
        .await;
    match got {
        Ok(r) if r.status().is_success() => {
            take_in(&sent, r.headers());
            true
        }
        Ok(r) => {
            crate::diag::warn(format!(
                "[zenith] sign-in not renewed: http {}",
                r.status().as_u16()
            ));
            false
        }
        Err(e) => {
            crate::diag::log(format!("[zenith] sign-in not renewed: {}", e.without_url()));
            false
        }
    }
}

/// Kopia sesji, która nie bierze nowych ciasteczek, po pewnym czasie zostaje przez Google wylogowana.
pub fn keep_signed_in() {
    crate::rt::spawn(async {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        loop {
            rotate().await;
            tokio::time::sleep(std::time::Duration::from_secs(600)).await;
        }
    });
}

fn session() -> Vec<StoredCookie> {
    SESSION.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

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

/// Zapis bieżącej sesji do pliku.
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

/// Sesja z pliku przy starcie; bez „zapamiętaj logowanie” plik znika.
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

pub fn forget_session() {
    act_as(Identity::default());
    SESSION.lock().unwrap_or_else(|e| e.into_inner()).clear();
    crate::ytm_api::clear_cookie_cache();
}

pub fn forget_ytm_session_file() -> Result<(), String> {
    let path = session_path()?;
    if path.exists() {
        fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(())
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
    fn a_renewed_cookie_replaces_the_old_one_and_a_deletion_does_not() {
        let old = vec![
            cv("SAPISID", "s", ".youtube.com"),
            cv("__Secure-1PSIDTS", "old", ".youtube.com"),
            cv("__Secure-1PSIDTS", "google", ".google.com"),
        ];
        let yt = "; Domain=.youtube.com; Path=/; Secure; HttpOnly";
        let line = |s: &str| format!("{s}{yt}");
        let all = [
            line("__Secure-1PSIDTS=new; Expires=Tue, 22-Dec-2037 10:00:00 GMT"),
            line("__Secure-3PSIDTS=three; Max-Age=600"),
            line("SAPISID=; Max-Age=0"),
            line("SAPISID=gone; Expires=Thu, 01-Jan-1970 00:00:00 GMT"),
            line("YSC=tracker"),
            "SAPISID=other; Domain=.example.com".to_string(),
        ];
        let lines: Vec<&str> = all.iter().map(String::as_str).collect();
        let (got, save) = renewed(&old, &lines, 1_800_000_000).unwrap();
        let values: Vec<&str> = got.iter().map(|c| c.value.as_str()).collect();
        assert_eq!(values, ["s", "new", "google", "three"]);
        assert!(save);
        let cc = line("__Secure-1PSIDCC=x");
        assert!(!renewed(&got, &[&cc], 0).unwrap().1);
        assert!(renewed(&got, &lines, 1_800_000_000).is_none());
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

pub fn accounts_native() -> Vec<AccountInfo> {
    with_accounts(|acc| infos(acc)).unwrap_or_default()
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

/// Wylogowanie: bieżące konto znika z listy, sesja z pamięci i pliku,
/// a profil okna logowania z dysku, żeby następne logowanie nie wpuściło od razu tego samego konta.
pub fn logout_native(persist: bool) {
    let active = accounts_native().into_iter().find(|a| a.active);
    if let Some(a) = active {
        let _ = forget_native(&a.id, persist);
    }
    forget_session();
    let _ = forget_ytm_session_file();
    crate::portable::forget_old_sign_in();
    if let Ok(dir) = crate::host::data_dir() {
        let _ = fs::remove_dir_all(dir.join(LOGIN_PROFILE_DIR));
    }
}

/// Katalog profilu okna logowania (dane WebView) w katalogu danych.
pub const LOGIN_PROFILE_DIR: &str = "webview-google-login";
