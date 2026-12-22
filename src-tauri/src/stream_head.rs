//! Początek strumienia pobrany przez sondę adresu; silnik dostaje go z pamięci, a nie drugi raz z sieci.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};

use axum::body::Bytes;
use axum::http::{header, HeaderValue};
use futures_util::Stream;
use tokio::sync::watch;

// po 96 KB na utwór, razem ok. 1,5 MB
const MAX_HEADS: usize = 16;

#[derive(Clone)]
pub struct Head {
    /// Ostatni bajt początku, numerowany jak w Content-Range.
    pub last: u64,
    pub total: u64,
    pub content_type: Option<HeaderValue>,
    chunks: watch::Receiver<Vec<Bytes>>,
}

fn heads() -> MutexGuard<'static, VecDeque<(String, Head)>> {
    static HEADS: Mutex<VecDeque<(String, Head)>> = Mutex::new(VecDeque::new());
    HEADS.lock().unwrap_or_else(|e| e.into_inner())
}

fn insert(all: &mut VecDeque<(String, Head)>, url: &str, head: Head) {
    all.retain(|(u, _)| u != url);
    all.push_back((url.to_string(), head));
    if all.len() > MAX_HEADS {
        all.pop_front();
    }
}

fn forget(url: &str) {
    heads().retain(|(u, _)| u != url);
}

/// Czyta odpowiedź w tle; początek można oddawać, zanim przyjdzie cały.
pub fn keep(url: &str, mut res: reqwest::Response) {
    let range = res.headers().get(header::CONTENT_RANGE);
    let Some((0, last, total)) = range
        .and_then(|v| v.to_str().ok())
        .and_then(crate::stream_proxy::parse_content_range)
        .filter(|(_, last, total)| last < total)
    else {
        return;
    };
    let (tx, chunks) = watch::channel(Vec::new());
    let head = Head {
        last,
        total,
        content_type: res.headers().get(header::CONTENT_TYPE).cloned(),
        chunks,
    };
    insert(&mut heads(), url, head);
    let url = url.to_string();
    tokio::spawn(async move {
        let mut left = last + 1;
        while let Ok(Some(c)) = res.chunk().await {
            left = left.saturating_sub(c.len() as u64);
            // własna kopia: kawałek trzymałby cały bufor gniazda, z którego pochodzi
            tx.send_modify(|v| v.push(Bytes::copy_from_slice(&c)));
        }
        if left > 0 {
            forget(&url);
        }
    });
}

pub fn get(url: &str) -> Option<Head> {
    let mut all = heads();
    let at = all.iter().position(|(u, _)| u == url)?;
    let entry = all.remove(at)?;
    let head = entry.1.clone();
    all.push_back(entry);
    Some(head)
}

impl Head {
    pub fn stream(self) -> impl Stream<Item = std::io::Result<Bytes>> + Send {
        let state = (self.chunks, 0, self.last + 1);
        futures_util::stream::unfold(state, |(mut rx, i, left)| async move {
            if left == 0 {
                return None;
            }
            loop {
                let next = rx.borrow_and_update().get(i).cloned();
                if let Some(c) = next {
                    let left = left.saturating_sub(c.len() as u64);
                    return Some((Ok(c), (rx, i + 1, left)));
                }
                if rx.changed().await.is_err() {
                    let err = std::io::Error::other("stream head cut short");
                    return Some((Err(err), (rx, i, 0)));
                }
            }
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use futures_util::StreamExt;

    /// Odpowiedź sondy, której kawałki przychodzą dopiero, gdy test je wyśle.
    pub(crate) fn response(
        range: &str,
    ) -> (
        tokio::sync::mpsc::UnboundedSender<std::io::Result<Vec<u8>>>,
        reqwest::Response,
    ) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let rx = futures_util::stream::unfold(rx, |mut rx| async { Some((rx.recv().await?, rx)) });
        let res = axum::http::Response::builder()
            .status(206)
            .header("Content-Range", range)
            .header("Content-Type", "audio/webm")
            .body(reqwest::Body::wrap_stream(rx))
            .unwrap();
        (tx, res.into())
    }

    #[tokio::test]
    async fn a_head_is_served_while_it_is_still_arriving() {
        let (tx, res) = response("bytes 0-5/100");
        keep("https://a.test/arriving", res);
        let head = get("https://a.test/arriving").unwrap();
        assert_eq!((head.last, head.total), (5, 100));
        let mut s = Box::pin(head.stream());
        tx.send(Ok(b"abc".to_vec())).unwrap();
        assert_eq!(s.next().await.unwrap().unwrap(), "abc");
        tx.send(Ok(b"def".to_vec())).unwrap();
        assert_eq!(s.next().await.unwrap().unwrap(), "def");
        assert!(s.next().await.is_none());
        drop(tx);
        let again = get("https://a.test/arriving").unwrap().stream();
        let all: Vec<_> = again.map(|c| c.unwrap()).collect().await;
        assert_eq!(all.concat(), b"abcdef");
    }

    #[tokio::test]
    async fn a_head_cut_short_ends_with_an_error_and_is_forgotten() {
        let (tx, res) = response("bytes 0-5/100");
        keep("https://a.test/cut", res);
        let head = get("https://a.test/cut").unwrap();
        tx.send(Ok(b"abc".to_vec())).unwrap();
        tx.send(Err(std::io::Error::other("reset"))).unwrap();
        let got: Vec<_> = head.stream().collect().await;
        assert_eq!(got.len(), 2);
        assert!(got[0].is_ok() && got[1].is_err());
        while get("https://a.test/cut").is_some() {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn only_the_start_of_a_file_is_kept() {
        let (_tx, res) = response("bytes 600-700/1000");
        keep("https://a.test/tail", res);
        assert!(get("https://a.test/tail").is_none());
    }

    #[test]
    fn the_oldest_head_goes_first() {
        let head = Head {
            last: 5,
            total: 100,
            content_type: None,
            chunks: watch::channel(Vec::new()).1,
        };
        let mut all = VecDeque::new();
        for i in 0..=MAX_HEADS {
            insert(&mut all, &i.to_string(), head.clone());
            insert(&mut all, "0", head.clone());
        }
        assert_eq!(all.len(), MAX_HEADS);
        assert!(all.iter().any(|(u, _)| u == "0"), "used a moment ago");
        assert!(all.iter().all(|(u, _)| u != "1"), "the oldest");
    }
}
