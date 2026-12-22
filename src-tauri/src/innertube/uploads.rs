//! Wgrywanie własnych plików do biblioteki YouTube Music; tagi i okładkę serwis czyta z samego pliku.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tokio::io::AsyncReadExt;

use super::cover::send;
use super::parse::encode_uri_component;
use super::{Ctx, SESSION_EXPIRED};

const UPLOAD: &str = "https://upload.youtube.com/upload/usermusic/http";
const TYPES: &[&str] = &["flac", "m4a", "mp3", "ogg", "opus", "wma"];
const LABEL: &str = "FLAC, M4A, MP3, Ogg, Opus, WMA";
/// Większego pliku YouTube Music nie przyjmuje.
const MAX_FILE: u64 = 300 << 20;
const CHUNK: usize = 256 << 10;
const STOPPED: &str = "stopped";

static BUSY: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Clone, Default, Debug, PartialEq)]
pub struct Report {
    added: usize,
    /// Pliki, które były już na koncie.
    known: usize,
    /// Nazwy plików powyżej limitu.
    big: Vec<String>,
    failed: Vec<String>,
    stopped: bool,
    expired: bool,
}

#[derive(Serialize, Clone, Default, Debug, PartialEq)]
struct Progress {
    done: usize,
    total: usize,
    /// Ile procent bieżącego pliku już poszło.
    percent: u64,
    /// Dopiero po ostatnim pliku.
    report: Option<Report>,
}

/// Plik po kawałku, żeby 300 MB nie leżało w pamięci; przerwanie urywa też wysyłkę w połowie.
fn chunks(
    file: tokio::fs::File,
    sent: impl Fn(u64) + Send + Sync + 'static,
) -> impl futures_util::Stream<Item = std::io::Result<Vec<u8>>> + Send {
    futures_util::stream::try_unfold((file, 0, sent), |(mut file, at, sent)| async move {
        if STOP.load(Ordering::SeqCst) {
            return Err(std::io::Error::other(STOPPED));
        }
        let mut buf = vec![0; CHUNK];
        let n = file.read(&mut buf).await?;
        buf.truncate(n);
        let at = at + n as u64;
        sent(at);
        Ok((n > 0).then_some((buf, (file, at, sent))))
    })
}

async fn upload(
    ctx: &Ctx,
    url: &str,
    path: &Path,
    name: &str,
    size: u64,
    sent: impl Fn(u64) + Send + Sync + 'static,
) -> Result<(), String> {
    let length = size.to_string();
    let start = [
        (
            "Content-Type",
            "application/x-www-form-urlencoded;charset=utf-8",
        ),
        ("X-Goog-Upload-Command", "start"),
        ("X-Goog-Upload-Header-Content-Length", length.as_str()),
    ];
    let body = format!("filename={}", encode_uri_component(name));
    let res = send(ctx, url, &start, body, 60).await?;
    let to = res
        .headers()
        .get("x-goog-upload-url")
        .and_then(|v| reqwest::Url::parse(v.to_str().ok()?).ok())
        // pod ten adres idzie ciasteczko konta, więc musi to być ten sam serwer
        .filter(|u| reqwest::Url::parse(url).is_ok_and(|asked| asked.origin() == u.origin()))
        .ok_or("upload: no address")?;
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|e| e.to_string())?;
    let finish = [
        ("Content-Length", length.as_str()),
        ("X-Goog-Upload-Command", "upload, finalize"),
        ("X-Goog-Upload-Offset", "0"),
    ];
    let body = reqwest::Body::wrap_stream(chunks(file, sent));
    // 300 MB na łączu 1 Mb/s to ok. 40 minut
    send(ctx, to.as_str(), &finish, body, 3600).await?;
    Ok(())
}

async fn run(
    ctx: &Ctx,
    url: &str,
    paths: &[PathBuf],
    tell: impl Fn(Progress) + Clone + Send + Sync + 'static,
) -> Report {
    let mut out = Report::default();
    let mut row = 0;
    for (done, path) in paths.iter().enumerate() {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let at = Progress {
            done,
            total: paths.len(),
            ..Default::default()
        };
        tell(at.clone());
        let size = tokio::fs::metadata(path).await.map_or(0, |m| m.len());
        if size >= MAX_FILE {
            out.big.push(name);
            continue;
        }
        let (tell, last) = (tell.clone(), std::sync::atomic::AtomicU64::new(0));
        let sent = move |bytes: u64| {
            let percent = bytes * 100 / size.max(1);
            if last.swap(percent, Ordering::Relaxed) != percent {
                tell(Progress {
                    percent,
                    ..at.clone()
                });
            }
        };
        let got = upload(ctx, url, path, &name, size, sent).await;
        if STOP.load(Ordering::SeqCst) {
            out.stopped = true;
            break;
        }
        match got {
            Ok(()) => out.added += 1,
            Err(e) if e == SESSION_EXPIRED => {
                out.expired = true;
                break;
            }
            Err(e) if e.ends_with(" 409") => out.known += 1,
            Err(e) => {
                crate::diag::warn(format!("[Zenith] {e}"));
                out.failed.push(name);
                row += 1;
                // trzy porażki z rzędu to brak sieci albo limit, a nie złe pliki
                if row == 3 {
                    out.stopped = true;
                    break;
                }
                continue;
            }
        }
        row = 0;
    }
    out
}

/// Wgrywa pliki po kolei. Postęp i wynik idą zdarzeniem `uploads`, bo okno może w tym czasie zniknąć.
fn begin(ctx: Ctx, paths: Vec<PathBuf>) {
    if paths.is_empty() || BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    STOP.store(false, Ordering::SeqCst);
    crate::rt::spawn(async move {
        let tell = move |p: Progress| crate::host::emit_to("main", "uploads", p);
        let url = format!("{UPLOAD}?authuser={}", ctx.who.auth_user);
        let report = run(&ctx, &url, &paths, tell).await;
        BUSY.store(false, Ordering::SeqCst);
        tell(Progress {
            done: paths.len(),
            total: paths.len(),
            percent: 0,
            report: Some(report),
        });
    });
}

/// uploads_add okna natywnego: pyta o pliki i wgrywa je w tle.
pub async fn uploads_native() -> Result<(), String> {
    let (ctx, _) = super::native::native()?;
    if ctx.authorization().is_empty() {
        return Err(SESSION_EXPIRED.into());
    }
    let ask = || rfd::FileDialog::new().add_filter(LABEL, TYPES).pick_files();
    let paths = crate::rt::spawn_blocking(ask)
        .await
        .map_err(|e| e.to_string())?;
    begin(ctx, paths.unwrap_or_default());
    Ok(())
}

/// Pyta o pliki i wgrywa je w tle.
#[tauri::command]
pub async fn uploads_add(window: tauri::WebviewWindow, lang: String) -> Result<(), String> {
    crate::auth_store::main_window_only(window.as_ref())?;
    let ctx = Ctx::new(window.as_ref(), &lang)?;
    if ctx.authorization().is_empty() {
        return Err(SESSION_EXPIRED.into());
    }
    let paths = crate::local_files::pick_files(&window, LABEL, TYPES).await?;
    begin(ctx, paths);
    Ok(())
}

#[tauri::command]
pub fn uploads_stop() {
    STOP.store(true, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::innertube::tests::{ctx, SIGNED};
    use axum::extract::Request;
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use std::sync::{Arc, Mutex};

    /// Adres i treść każdego przyjętego pliku.
    type Seen = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

    /// Zapisuje przyjęte pliki; przy „obcy” w nazwie podaje adres wysyłki na innym serwerze.
    async fn serve(seen: Seen) -> String {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = format!("http://{}", l.local_addr().unwrap());
        let here = host.clone();
        let app = axum::Router::new().fallback(move |req: Request| {
            let (seen, here) = (seen.clone(), here.clone());
            async move {
                let headers = req.headers().clone();
                let head = |k: &str| headers[k].to_str().unwrap().to_string();
                assert!(head("authorization").starts_with("SAPISIDHASH"));
                let (cmd, uri) = (head("x-goog-upload-command"), req.uri().to_string());
                if cmd == "start" {
                    let size = head("x-goog-upload-header-content-length");
                    let body = axum::body::to_bytes(req.into_body(), 1 << 20).await;
                    let body = String::from_utf8(body.unwrap().to_vec()).unwrap();
                    let host = if body.contains("obcy") {
                        "https://example.com"
                    } else {
                        &here
                    };
                    let to = format!("{host}/up?{body}&size={size}");
                    return ([("x-goog-upload-url", to)], "").into_response();
                }
                let length = head("content-length");
                assert!(uri.ends_with(&format!("&size={length}")));
                let body = axum::body::to_bytes(req.into_body(), 4 << 20)
                    .await
                    .unwrap();
                seen.lock().unwrap().push((uri.clone(), body.to_vec()));
                if uri.contains("znany") {
                    return StatusCode::CONFLICT.into_response();
                }
                "".into_response()
            }
        });
        tokio::spawn(async move { axum::serve(l, app).await });
        host
    }

    #[tokio::test]
    async fn files_go_one_by_one_and_only_to_the_same_server() {
        let dir = std::env::temp_dir().join(format!("zenith-uploads-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let put = |name: &str, body: &[u8]| {
            let p = dir.join(name);
            std::fs::write(&p, body).unwrap();
            p
        };
        let music = vec![7; CHUNK + 900];
        let mut paths = vec![
            put("Zażółć & jaźń.mp3", &music),
            put("znany.flac", b"abc"),
            put("obcy.ogg", b"abc"),
        ];
        let big = dir.join("wielki.flac");
        std::fs::File::create(&big)
            .unwrap()
            .set_len(MAX_FILE)
            .unwrap();
        paths.push(big);
        let seen = Arc::default();
        let host = serve(Arc::clone(&seen)).await;
        let http = crate::lyrics::http::Http::api().unwrap();
        let told: Arc<Mutex<Vec<(usize, u64)>>> = Arc::default();
        let log = told.clone();
        let tell = move |p: Progress| log.lock().unwrap().push((p.done, p.percent));
        let got = run(&ctx(SIGNED, http, "pl"), &host, &paths, tell).await;
        let want = Report {
            added: 1,
            known: 1,
            big: vec!["wielki.flac".into()],
            failed: vec!["obcy.ogg".into()],
            ..Default::default()
        };
        assert_eq!(got, want);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[0]
            .0
            .starts_with("/up?filename=Za%C5%BC%C3%B3%C5%82%C4%87%20%26%20ja%C5%BA%C5%84.mp3&"));
        assert_eq!(seen[0].1, music);
        let told = told.lock().unwrap();
        assert_eq!(told[..3], [(0, 0), (0, 99), (0, 100)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
