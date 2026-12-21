use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

// nowa próba logowania przejmuje port; poprzednie czekanie (zamknięta karta, błąd) kończy się przy następnym obrocie
static ATTEMPT: AtomicU64 = AtomicU64::new(0);
static OWNERS: Mutex<Vec<(u16, u64)>> = Mutex::new(Vec::new());

fn claim(port: u16) -> u64 {
    let me = ATTEMPT.fetch_add(1, Ordering::SeqCst) + 1;
    let mut o = OWNERS.lock().unwrap_or_else(|p| p.into_inner());
    o.retain(|(p, _)| *p != port);
    o.push((port, me));
    me
}

fn owns(port: u16, me: u64) -> bool {
    OWNERS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&(port, me))
}

fn bind(port: u16) -> std::io::Result<TcpListener> {
    let mut tries = 0;
    loop {
        match TcpListener::bind(("127.0.0.1", port)) {
            Err(_) if tries < 10 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            r => return r,
        }
    }
}

const PAGE_OK: &str = "<!doctype html><meta charset=utf-8><title>Zenith</title><body style=\"font-family:sans-serif;background:#111;color:#eee;text-align:center;padding-top:20vh\"><h2>Spotify is connected</h2><p>You can close this tab and go back to Zenith.</p>";
const PAGE_ERR: &str = "<!doctype html><meta charset=utf-8><title>Zenith</title><body style=\"font-family:sans-serif;background:#111;color:#eee;text-align:center;padding-top:20vh\"><h2>Spotify did not connect</h2><p>Go back to Zenith and try again.</p>";

pub fn parse_callback(request_line: &str) -> Option<Vec<(String, String)>> {
    let target = request_line.split_whitespace().nth(1)?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != "/callback" {
        return None;
    }
    Some(
        url::form_urlencoded::parse(query.as_bytes())
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect(),
    )
}

fn wait(port: u16, state: String, timeout: Duration) -> Result<String, String> {
    let me = claim(port);
    let listener = bind(port).map_err(|e| format!("port {port} is busy: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let start = Instant::now();
    loop {
        if !owns(port, me) {
            return Err("superseded".into());
        }
        if start.elapsed() > timeout {
            return Err("timed out waiting for Spotify".into());
        }
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(150));
            continue;
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]);
        let Some(params) = parse_callback(req.lines().next().unwrap_or("")) else {
            let _ = stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            continue;
        };
        let get = |k: &str| params.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
        let ok = get("state").as_deref() == Some(state.as_str()) && get("code").is_some();
        let body = if ok { PAGE_OK } else { PAGE_ERR };
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        if ok {
            return Ok(get("code").unwrap_or_default());
        }
        // dowolna strona może trafić w ten port; logowanie przerywa tylko odmowa z naszym state
        if get("state").as_deref() == Some(state.as_str()) {
            return Err(get("error").unwrap_or_else(|| "state mismatch".into()));
        }
    }
}

#[tauri::command]
pub async fn spotify_wait_for_code(
    port: u16,
    state: String,
    timeout_secs: u64,
) -> Result<String, String> {
    crate::rt::spawn_blocking(move || wait(port, state, Duration::from_secs(timeout_secs.min(900))))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_code_and_state() {
        let p = parse_callback("GET /callback?code=abc%2B1&state=xyz HTTP/1.1").unwrap();
        assert!(p.contains(&("code".into(), "abc+1".into())));
        assert!(p.contains(&("state".into(), "xyz".into())));
        assert!(parse_callback("GET /favicon.ico HTTP/1.1").is_none());
    }

    #[test]
    fn a_new_attempt_takes_the_port_from_an_abandoned_one() {
        let port = 18767;
        let old = std::thread::spawn(move || wait(port, "a".into(), Duration::from_secs(30)));
        std::thread::sleep(Duration::from_millis(300));
        let new = std::thread::spawn(move || wait(port, "b".into(), Duration::from_secs(5)));
        assert_eq!(old.join().unwrap().unwrap_err(), "superseded");
        std::thread::sleep(Duration::from_millis(300));
        let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.write_all(b"GET /callback?code=NEW&state=b HTTP/1.1\r\n\r\n")
            .unwrap();
        let _ = c.read_to_string(&mut String::new());
        assert_eq!(new.join().unwrap().unwrap(), "NEW");
    }

    #[test]
    fn full_redirect_roundtrip() {
        let port = 18766;
        let h = std::thread::spawn(move || wait(port, "s1".into(), Duration::from_secs(5)));
        std::thread::sleep(Duration::from_millis(300));
        let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.write_all(b"GET /callback?code=C0DE&state=s1 HTTP/1.1\r\nHost: x\r\n\r\n")
            .unwrap();
        let mut out = String::new();
        let _ = c.read_to_string(&mut out);
        assert!(out.contains("Spotify is connected"));
        assert_eq!(h.join().unwrap().unwrap(), "C0DE");
    }
}

// tokeny Spotify pozwalają zmieniać playlisty, więc leżą zaszyfrowane jak sesje Last.fm i YouTube
fn token_path() -> Option<std::path::PathBuf> {
    let dir = crate::host::data_dir().ok()?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("spotify.bin"))
}

#[tauri::command(async)]
// brak pliku to „niepołączone”, a nieczytelny plik to błąd, którego okno nie może pokazać jako braku połączenia
pub fn spotify_token_load(webview: tauri::Webview) -> Result<Option<String>, String> {
    crate::auth_store::main_window_only(&webview)?;
    token_read()
}

pub(crate) fn token_read() -> Result<Option<String>, String> {
    let p = token_path().ok_or("no app data dir")?;
    if !p.exists() {
        return Ok(None);
    }
    crate::secret_store::read_session(&p).map(|(json, _)| Some(json))
}

#[tauri::command(async)]
pub fn spotify_token_save(webview: tauri::Webview, body: Option<String>) -> Result<(), String> {
    crate::auth_store::main_window_only(&webview)?;
    token_write(body)
}

pub(crate) fn token_write(body: Option<String>) -> Result<(), String> {
    let p = token_path().ok_or("no app data dir")?;
    match body {
        Some(b) => crate::secret_store::write_session(&p, &b),
        None => {
            let _ = std::fs::remove_file(p);
            Ok(())
        }
    }
}
