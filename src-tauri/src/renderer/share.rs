//! Utwór z dysku albo z własnego serwera dla telewizora, który nie sięgnie do proxy na 127.0.0.1.
//! Serwer słucha tylko na karcie widzącej odbiornik, tylko w czasie przesyłania i tylko pod adresem z losowym kluczem.

use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::Response;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

struct Share {
    at: SocketAddr,
    key: String,
    // odbiornik bywa w trakcie dogrywania poprzedniego utworu, gdy dostaje następny
    ids: Mutex<[String; 2]>,
}

static OPEN: Mutex<Option<(Arc<Share>, tokio::task::AbortHandle)>> = Mutex::new(None);

pub fn close() {
    if let Some((_, task)) = OPEN.lock().unwrap_or_else(|e| e.into_inner()).take() {
        task.abort();
    }
}

/// Nasz adres na tej karcie sieciowej, przez którą widać odbiornik.
pub(crate) fn toward(to: IpAddr) -> Option<IpAddr> {
    let s = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    s.connect((to, 9)).ok()?;
    Some(s.local_addr().ok()?.ip()).filter(|ip| !ip.is_unspecified())
}

async fn opened(ip: IpAddr) -> Result<Arc<Share>, String> {
    if let Some((s, _)) = OPEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if s.at.ip() == ip {
            return Ok(s.clone());
        }
    }
    let l = tokio::net::TcpListener::bind((ip, 0))
        .await
        .map_err(|e| e.to_string())?;
    let share = Arc::new(Share {
        at: l.local_addr().map_err(|e| e.to_string())?,
        key: crate::remote::random_hex(16).ok_or("no randomness")?,
        ids: Mutex::default(),
    });
    let app = axum::Router::new()
        .route("/{key}/{id}", axum::routing::get(give))
        .with_state(share.clone());
    let task = tokio::spawn(async move {
        let _ = axum::serve(l, app).await;
    });
    let new = (share.clone(), task.abort_handle());
    let old = OPEN.lock().unwrap_or_else(|e| e.into_inner()).replace(new);
    if let Some((_, task)) = old {
        task.abort();
    }
    Ok(share)
}

/// Adres utworu dla odbiornika; rodzaj pliku idzie w zapytaniu, jak w linkach YouTube.
pub async fn url(id: &str, device: &str) -> Result<String, String> {
    let ip = device.parse().ok().and_then(toward).ok_or("connect")?;
    let own = id.to_string();
    let mime = crate::rt::spawn_blocking(move || match file(&own) {
        Some(p) => {
            use std::io::Read;
            let mut head = [0u8; 12];
            let n = std::fs::File::open(p).ok()?.read(&mut head).ok()?;
            Some(crate::downloads::sniff_mime(&head[..n]))
        }
        None => crate::media_server::mime(&own),
    });
    let mime = mime.await.ok().flatten().ok_or("no stream")?;
    let s = opened(ip).await?;
    let mut ids = s.ids.lock().unwrap_or_else(|e| e.into_inner());
    if ids[1] != id {
        ids.swap(0, 1);
        ids[1] = id.to_string();
    }
    let mime = mime.replace('/', "%2F");
    Ok(format!("http://{}/{}/{id}?mime={mime}", s.at, s.key))
}

fn file(id: &str) -> Option<PathBuf> {
    crate::downloads::source_for(id)
}

async fn give(
    State(s): State<Arc<Share>>,
    Path((key, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    let known = s.ids.lock().is_ok_and(|ids| ids.contains(&id));
    if !crate::remote::ct_eq(&key, &s.key) || id.is_empty() || !known {
        return Err(StatusCode::NOT_FOUND);
    }
    let own = id.clone();
    let path = crate::rt::spawn_blocking(move || file(&own)).await;
    match path.ok().flatten() {
        Some(p) => from_disk(p, &headers).await.ok_or(StatusCode::NOT_FOUND)?,
        None => crate::stream_proxy::from_server(&id, &headers).await,
    }
}

async fn from_disk(path: PathBuf, headers: &HeaderMap) -> Option<Result<Response, StatusCode>> {
    const PIECE: usize = 256 * 1024;
    let mut f = tokio::fs::File::open(path).await.ok()?;
    let len = f.metadata().await.ok()?.len();
    let mut head = [0u8; 12];
    let n = f.read(&mut head).await.ok()?;
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let part = crate::downloads::parse_range(range, len);
    let (start, end) = part.unwrap_or((0, len.checked_sub(1)?));
    f.seek(std::io::SeekFrom::Start(start)).await.ok()?;
    let body = futures_util::stream::try_unfold((f, end + 1 - start), |(mut f, left)| async move {
        if left == 0 {
            return Ok::<_, std::io::Error>(None);
        }
        let mut b = vec![0u8; PIECE.min(left as usize)];
        f.read_exact(&mut b).await?;
        let left = left - b.len() as u64;
        Ok(Some((Bytes::from(b), (f, left))))
    });
    let mut r = Response::builder()
        .header(
            header::CONTENT_TYPE,
            crate::downloads::sniff_mime(&head[..n]),
        )
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, end + 1 - start)
        // Chromecast odtwarza stroną internetową, a ta czyta zakresy tylko za zgodą serwera
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        // bez tego część telewizorów nie pozwala przewijać
        .header("transferMode.dlna.org", "Streaming")
        .header("contentFeatures.dlna.org", "DLNA.ORG_OP=01");
    if part.is_some() {
        let span = format!("bytes {start}-{end}/{len}");
        r = r
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_RANGE, span);
    }
    let r = r.body(Body::from_stream(body));
    Some(r.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_tv_gets_the_whole_file_or_the_range_it_asked_for() {
        let all: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
        let all = [b"fLaC".to_vec(), all].concat();
        let p = std::env::temp_dir().join(format!("zenith-share-{}.flac", std::process::id()));
        std::fs::write(&p, &all).unwrap();
        let read = |h: HeaderMap| {
            let p = p.clone();
            async move {
                let r = from_disk(p, &h).await.unwrap().unwrap();
                let (code, kind) = (r.status(), r.headers()[header::CONTENT_TYPE].clone());
                let len = r.headers()[header::CONTENT_LENGTH].clone();
                let b = axum::body::to_bytes(r.into_body(), usize::MAX)
                    .await
                    .unwrap();
                assert_eq!(len.to_str().unwrap(), b.len().to_string());
                assert_eq!(kind, "audio/flac");
                (code, b)
            }
        };
        let (code, b) = read(HeaderMap::new()).await;
        assert!(code == StatusCode::OK && b == all);
        let mut h = HeaderMap::new();
        h.insert(header::RANGE, "bytes=300000-300009".parse().unwrap());
        let (code, b) = read(h).await;
        assert_eq!(code, StatusCode::PARTIAL_CONTENT);
        assert_eq!(b, all[300_000..=300_009]);
        let _ = std::fs::remove_file(p);
    }

    #[tokio::test]
    async fn only_the_two_last_songs_open_and_only_with_the_key() {
        let s = Arc::new(Share {
            at: "127.0.0.1:1".parse().unwrap(),
            key: "k".into(),
            ids: Mutex::new([String::new(), "aaaaaaaaaaL".into()]),
        });
        for (key, id) in [("x", "aaaaaaaaaaL"), ("k", "bbbbbbbbbbL"), ("k", "")] {
            let at = Path((key.to_string(), id.to_string()));
            let r = give(State(s.clone()), at, HeaderMap::new()).await;
            assert_eq!(r.err(), Some(StatusCode::NOT_FOUND));
        }
    }
}
