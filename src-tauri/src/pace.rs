// Tempo zapytań do YouTube: pojedyncze akcje idą od razu, a zalew z długiej listy albo pętli czeka w kolejce.
// Po 429 zapytania stoją coraz dłużej, bo dobijanie się przedłuża blokadę.
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const BURST: f64 = 30.0;
const PER_SEC: f64 = 5.0;
const PAUSE: Duration = Duration::from_secs(10);
const LONGEST: Duration = Duration::from_secs(160);

struct Pace {
    /// wolne zapytania; ujemne to kolejka czekających
    room: f64,
    at: Option<Instant>,
    until: Option<Instant>,
    /// odmowy pod rząd
    refused: u32,
}

static PACE: Mutex<Pace> = Mutex::new(Pace {
    room: BURST,
    at: None,
    until: None,
    refused: 0,
});

impl Pace {
    /// Ile czekać z tym zapytaniem; Err w trakcie przerwy po odmowie.
    fn turn(&mut self, now: Instant) -> Result<Duration, Duration> {
        if let Some(left) = self.until.and_then(|u| u.checked_duration_since(now)) {
            return Err(left);
        }
        let gone = self
            .at
            .map_or(0.0, |at| now.duration_since(at).as_secs_f64());
        self.at = Some(now);
        self.room = (self.room + gone * PER_SEC).min(BURST) - 1.0;
        Ok(Duration::from_secs_f64((-self.room / PER_SEC).max(0.0)))
    }

    /// Przerwa po odmowie; odpowiedzi na zapytania wysłane przed nią już jej nie wydłużają.
    fn seen(&mut self, status: u16, now: Instant) -> Option<Duration> {
        if status != 429 {
            self.refused = 0;
            return None;
        }
        if self.until.is_some_and(|u| u > now) {
            return None;
        }
        let pause = (PAUSE * 2u32.pow(self.refused.min(4))).min(LONGEST);
        self.refused += 1;
        self.until = Some(now + pause);
        Some(pause)
    }
}

fn pace() -> std::sync::MutexGuard<'static, Pace> {
    PACE.lock().unwrap_or_else(|p| p.into_inner())
}

pub(crate) fn applies(url: &str) -> bool {
    let ours = ["https://music.youtube.com/", "https://www.youtube.com/"];
    ours.iter().any(|h| url.starts_with(h))
}

static REFUSED: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

/// Odmowy YouTube od startu programu: 429, 403 i prośby o potwierdzenie, że to nie bot.
pub fn refusals() -> [u32; 3] {
    std::array::from_fn(|i| REFUSED[i].load(Ordering::Relaxed))
}

pub(crate) fn count(status: u16) {
    match status {
        429 => REFUSED[0].fetch_add(1, Ordering::Relaxed),
        403 | 410 => REFUSED[1].fetch_add(1, Ordering::Relaxed),
        _ => 0,
    };
}

pub(crate) fn count_bot() {
    REFUSED[2].fetch_add(1, Ordering::Relaxed);
}

/// Ile jeszcze nie wolno pytać.
pub fn left() -> Option<Duration> {
    let until = pace().until?;
    until.checked_duration_since(Instant::now())
}

/// Miejsce poza kolejką dla granego utworu; krótką przerwę odczeka, a false znaczy, że ta potrwa dłużej.
pub(crate) async fn urgent() -> bool {
    let wait = left().unwrap_or_default();
    if wait > PAUSE {
        return false;
    }
    tokio::time::sleep(wait).await;
    let _ = pace().turn(Instant::now());
    true
}

pub(crate) async fn turn() -> Result<(), String> {
    let wait = pace().turn(Instant::now());
    match wait {
        Ok(wait) => {
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
            Ok(())
        }
        Err(left) => Err(format!("HTTP 429, retry in {} s", left.as_secs() + 1)),
    }
}

/// Strona YouTube spoza API, bez której utwór nie zagra; None także w trakcie przerwy.
pub(crate) async fn page(ask: reqwest::RequestBuilder) -> Option<String> {
    urgent().await.then_some(())?;
    let r = ask.send().await.ok()?;
    seen(r.status().as_u16());
    // `text()` trzyma naraz trzy kopie treści, a skrypt odtwarzacza ma 3 MB
    let body = crate::rules::body(r, 32 << 20).await.ok()?;
    let text = String::from_utf8(body);
    Some(text.unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

pub(crate) fn seen(status: u16) {
    count(status);
    let pause = pace().seen(status, Instant::now());
    if let Some(p) = pause {
        crate::diag::warn(format!(
            "[youtube] HTTP 429, no requests for {} s",
            p.as_secs()
        ));
        crate::host::emit("zenith-youtube-paused", ());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_youtube_page_counts_and_nothing_else_does() {
        assert!(applies("https://music.youtube.com/youtubei/v1/browse"));
        assert!(applies("https://www.youtube.com/youtubei/v1/next?a=b"));
        assert!(applies("https://music.youtube.com/@artist"));
        assert!(!applies(
            "https://lrclib.net/api/get?u=https://www.youtube.com/"
        ));
    }

    #[test]
    fn a_burst_goes_through_and_a_flood_waits_its_turn() {
        let t = Instant::now();
        let mut p = Pace {
            room: BURST,
            at: None,
            until: None,
            refused: 0,
        };
        for _ in 0..30 {
            assert_eq!(p.turn(t), Ok(Duration::ZERO));
        }
        assert_eq!(p.turn(t), Ok(Duration::from_millis(200)));
        assert_eq!(p.turn(t), Ok(Duration::from_millis(400)));
        assert_eq!(p.turn(t + Duration::from_secs(60)), Ok(Duration::ZERO));
    }

    #[test]
    fn each_refusal_doubles_the_pause_until_something_works() {
        let t = Instant::now();
        let mut p = Pace {
            room: BURST,
            at: None,
            until: None,
            refused: 0,
        };
        assert_eq!(p.seen(429, t), Some(PAUSE));
        // drugie z równoległych zapytań dostaje tę samą odmowę
        assert_eq!(p.seen(429, t), None);
        assert!(p.turn(t + Duration::from_secs(9)).is_err());
        let later = t + Duration::from_secs(11);
        assert!(p.turn(later).is_ok());
        assert_eq!(p.seen(429, later), Some(PAUSE * 2));
        p.seen(200, later);
        assert_eq!(p.seen(429, later + PAUSE * 3), Some(PAUSE));
    }
}
