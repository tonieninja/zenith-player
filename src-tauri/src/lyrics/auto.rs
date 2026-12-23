use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{sleep_until, timeout, Instant};

use super::matching::{in_other_script, pick_best_synced, should_show_early_plain, sync_agrees};
use super::{Failure, LyricsResult, Provider};

pub(crate) const ALL_OFF: &str = "All lyrics sources are turned off";
const FIRST_GRACE: Duration = Duration::from_millis(1500);
const SECOND_GRACE: Duration = Duration::from_millis(1200);
const SECOND_WAVE_MAX: Duration = Duration::from_millis(6000);

pub(crate) type Fetch =
    Arc<dyn Fn(Provider) -> BoxFuture<'static, Result<Option<LyricsResult>, String>> + Send + Sync>;
pub(crate) type Notify = Arc<dyn Fn(LyricsResult) + Send + Sync>;

pub(crate) struct Request {
    pub preferred: String,
    pub enabled: Vec<Provider>,
    pub order: Vec<Provider>,
    pub upgrade: bool,
    // źródło z czasami słów wygrywa z kolejnością użytkownika tylko wtedy, gdy słowa będą widoczne
    pub words: bool,
    // tytuł albo wykonawca nie jest zapisany łacinką, więc oryginał wygrywa z angielską wersją i transkrypcją
    pub native: bool,
}

fn timeout_ms(p: Provider) -> u64 {
    match p {
        Provider::Musixmatch => 16_000,
        Provider::Genius => 15_000,
        Provider::YouTubeMusic | Provider::Kugou => 12_000,
        Provider::LyricsOvh => 8_000,
        Provider::Lrclib
        | Provider::LyricsPlus
        | Provider::Boidu
        | Provider::Unison
        | Provider::Netease
        | Provider::QqMusic => 10_000,
    }
}

fn failure(provider: &str, reason: impl Into<String>) -> Failure {
    Failure {
        provider: provider.into(),
        reason: reason.into(),
        unanswered: false,
    }
}

fn empty(provider: &str, failures: Vec<Failure>) -> LyricsResult {
    LyricsResult {
        provider: provider.into(),
        failures: Some(failures),
        ..Default::default()
    }
}

struct Attempt {
    res: Option<LyricsResult>,
    failure: Option<Failure>,
}

#[derive(Default)]
struct Run {
    failures: Vec<Failure>,
    hits: Vec<LyricsResult>,
    plain_fallback: Option<LyricsResult>,
    shown_plain: Option<LyricsResult>,
    shown_hit: Option<usize>,
    shown: Option<LyricsResult>,
    done: bool,
}

/// Zadania przerywane razem z wynikiem: po odpowiedzi nikt już nie czeka na resztę źródeł.
struct Tasks<T>(Vec<JoinHandle<T>>);

impl<T> Drop for Tasks<T> {
    fn drop(&mut self) {
        self.0.iter().for_each(JoinHandle::abort);
    }
}

impl<T> Tasks<T> {
    async fn join(&mut self) {
        for h in &mut self.0 {
            let _ = h.await;
        }
    }
}

struct Wave {
    tasks: Tasks<()>,
    rx: mpsc::UnboundedReceiver<bool>,
}

/// Czeka na całą falę, ale po pierwszym tekście z czasami już tylko `grace`, a z `cap` najwyżej tyle.
async fn settle(wave: &mut Wave, grace: Duration, cap: Option<Duration>) {
    let mut left = wave.tasks.0.len();
    let mut deadline = cap.map(|c| Instant::now() + c);
    let mut graced = false;
    while left > 0 {
        let wait = async {
            match deadline {
                Some(d) => sleep_until(d).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            got = wave.rx.recv() => {
                let Some(good) = got else { break };
                left -= 1;
                if good && !graced && left > 0 {
                    graced = true;
                    let g = Instant::now() + grace;
                    deadline = Some(deadline.map_or(g, |d| d.min(g)));
                }
            }
            () = wait => break,
        }
    }
}

#[derive(Clone)]
struct Auto {
    fetch: Fetch,
    notify: Option<Notify>,
    explicit: bool,
    live: bool,
    words: bool,
    native: bool,
    order: Arc<Vec<Provider>>,
    run: Arc<Mutex<Run>>,
}

impl Auto {
    fn lock(&self) -> MutexGuard<'_, Run> {
        self.run.lock().unwrap_or_else(|e| e.into_inner())
    }

    // wynik, który dotrze już po odpowiedzi końcowej, nie może jej nadpisać
    fn emit(&self, run: &Run, res: LyricsResult) {
        if let Some(n) = self.notify.as_ref().filter(|_| !run.done) {
            n(res);
        }
    }

    fn rank(&self, name: &str) -> i32 {
        self.order
            .iter()
            .position(|p| p.name() == name)
            .map_or(-1, |i| i as i32)
    }

    fn pick(&self, run: &Run) -> usize {
        let all = 0..run.hits.len();
        let own: Vec<usize> = all
            .filter(|&i| self.native && in_other_script(&run.hits[i]))
            .collect();
        if own.is_empty() || own.len() == run.hits.len() {
            return pick_best_synced(&run.hits, self.words, |n| self.rank(n)).unwrap_or(0);
        }
        let hits: Vec<LyricsResult> = own.iter().map(|&i| run.hits[i].clone()).collect();
        pick_best_synced(&hits, self.words, |n| self.rank(n)).map_or(own[0], |i| own[i])
    }

    // zweryfikowany zwykły tekst od razu na ekran, także w Auto; wynik z czasami podmienia go później
    fn maybe_plain(&self, res: &LyricsResult) {
        let mut run = self.lock();
        if run.shown_plain.is_some() || !should_show_early_plain(res) {
            return;
        }
        run.shown_plain = Some(res.clone());
        self.emit(&run, res.clone());
    }

    async fn attempt(&self, p: Provider) -> Attempt {
        let ms = timeout_ms(p);
        let Ok(out) = timeout(Duration::from_millis(ms), (self.fetch)(p)).await else {
            let reason = format!("{} timed out after {}s", p.name(), ms / 1000);
            return Attempt {
                res: None,
                failure: Some(Failure {
                    unanswered: true,
                    ..failure(p.name(), reason)
                }),
            };
        };
        match out {
            Ok(Some(res)) if res.has_synced() || res.has_text() => {
                if p == Provider::LyricsOvh && !self.explicit {
                    let reason =
                        "Lyrics.ovh result skipped until a title/artist match can be verified";
                    return Attempt {
                        res: None,
                        failure: Some(failure(p.name(), reason)),
                    };
                }
                self.maybe_plain(&res);
                Attempt {
                    res: Some(res),
                    failure: None,
                }
            }
            Ok(_) => Attempt {
                res: None,
                failure: Some(failure(p.name(), "No lyrics found for this track")),
            },
            Err(e) => Attempt {
                res: None,
                failure: Some(Failure {
                    unanswered: e.contains(super::http::NO_CONNECTION),
                    ..failure(p.name(), e)
                }),
            },
        }
    }

    // przełączamy tylko, gdy nowe źródło zmienia zwycięzcę, więc tekst zmienia się najwyżej raz na źródło
    fn upgrade(&self, run: &mut Run) {
        let best = self.pick(run);
        let Some(was) = run.shown_hit.filter(|i| *i != best) else {
            return;
        };
        let shown = LyricsResult {
            upgraded_from: Some(run.hits[was].provider.clone()),
            ..run.hits[best].clone()
        };
        run.shown_hit = Some(best);
        run.shown = Some(shown.clone());
        self.emit(run, shown);
    }

    fn collect(&self, x: Attempt) -> bool {
        let mut run = self.lock();
        run.failures.extend(x.failure);
        let Some(res) = x.res else {
            return false;
        };
        if res.has_synced() {
            run.hits.push(res);
            if self.live {
                self.upgrade(&mut run);
            }
            return true;
        }
        if res.has_text() && run.plain_fallback.is_none() {
            run.plain_fallback = Some(res);
        }
        false
    }

    fn spawn(&self, p: Provider) -> JoinHandle<Attempt> {
        let me = self.clone();
        tokio::spawn(async move { me.attempt(p).await })
    }

    fn wave(&self, providers: &[Provider]) -> Wave {
        let (tx, rx) = mpsc::unbounded_channel();
        let tasks = providers
            .iter()
            .map(|&p| {
                let (me, tx) = (self.clone(), tx.clone());
                tokio::spawn(async move {
                    let x = me.attempt(p).await;
                    let _ = tx.send(me.collect(x));
                })
            })
            .collect();
        Wave {
            tasks: Tasks(tasks),
            rx,
        }
    }

    fn show(&self) {
        let mut run = self.lock();
        let best = self.pick(&run);
        let shown = run.hits[best].clone();
        run.shown_hit = Some(best);
        run.shown = Some(shown.clone());
        if self.live {
            self.emit(&run, shown);
        }
    }

    fn shown(&self) -> LyricsResult {
        let run = self.lock();
        LyricsResult {
            failures: Some(run.failures.clone()),
            ..run.shown.clone().unwrap_or_default()
        }
    }

    async fn auto(&self, enabled: &[Provider]) -> LyricsResult {
        if enabled.is_empty() {
            return empty("Auto", vec![failure("Auto", ALL_OFF)]);
        }
        // YouTube Music i Genius dają głównie zwykły tekst, a Lyrics.ovh nie ma czym zweryfikować dopasowania
        let racing: Vec<Provider> = enabled
            .iter()
            .copied()
            .filter(|p| {
                ![
                    Provider::YouTubeMusic,
                    Provider::Genius,
                    Provider::LyricsOvh,
                ]
                .contains(p)
            })
            .collect();
        let (head, tail) = racing.split_at(racing.len().min(4));
        // YouTube Music od razu, bo zwykły tekst daje w sekundę; Genius po pudle, bo przy przewijaniu kończy się na 429
        let mut fallbacks = Tasks(Vec::new());
        if enabled.contains(&Provider::YouTubeMusic) {
            fallbacks.0.push(self.spawn(Provider::YouTubeMusic));
        }
        let mut first = self.wave(head);
        settle(&mut first, FIRST_GRACE, None).await;

        let (count, agreeing, original) = {
            let run = self.lock();
            let h = &run.hits;
            let agree = (0..h.len()).any(|i| {
                (i + 1..h.len()).any(|j| {
                    sync_agrees(
                        h[i].synced.as_deref().unwrap_or(&[]),
                        h[j].synced.as_deref().unwrap_or(&[]),
                    )
                })
            });
            (
                h.len(),
                agree,
                !self.native || h.iter().any(in_other_script),
            )
        };
        if count > 0 {
            if original && (count == 1 || agreeing) {
                self.show();
                if self.live {
                    first.tasks.join().await;
                }
                return self.shown();
            }
            // każde źródło mówi co innego (inna wersja, romaji, przesunięte czasy): druga fala rozstrzyga
            if !self.live {
                let mut second = self.wave(tail);
                settle(&mut second, SECOND_GRACE, Some(SECOND_WAVE_MAX)).await;
                self.show();
                return self.shown();
            }
            self.show();
            let mut second = self.wave(tail);
            tokio::join!(
                first.tasks.join(),
                settle(&mut second, SECOND_GRACE, Some(SECOND_WAVE_MAX))
            );
            return self.shown();
        }
        if enabled.contains(&Provider::Genius) {
            fallbacks.0.push(self.spawn(Provider::Genius));
        }

        // druga fala rusza dopiero po pudle, żeby przy każdej piosence nie pytać ośmiu serwisów
        let mut second = self.wave(tail);
        settle(&mut second, SECOND_GRACE, Some(SECOND_WAVE_MAX)).await;
        if !self.lock().hits.is_empty() {
            self.show();
            return self.shown();
        }

        for h in &mut fallbacks.0 {
            let Ok(x) = h.await else { continue };
            let mut run = self.lock();
            run.failures.extend(x.failure);
            let Some(res) = x.res else { continue };
            if res.has_synced() {
                return res;
            }
            if res.has_text() && run.plain_fallback.is_none() {
                run.plain_fallback = Some(res);
            }
        }

        let mut run = self.lock();
        match run
            .shown_plain
            .clone()
            .or_else(|| run.plain_fallback.clone())
        {
            Some(plain) => plain,
            None => empty("Auto", std::mem::take(&mut run.failures)),
        }
    }
}

pub(crate) async fn get_lyrics(fetch: Fetch, notify: Option<Notify>, req: Request) -> LyricsResult {
    let explicit = !req.preferred.is_empty() && req.preferred != "Auto";
    let auto = Auto {
        live: notify.is_some() && req.upgrade,
        words: req.words,
        native: req.native,
        fetch,
        notify,
        explicit,
        order: Arc::new(req.order),
        run: Arc::default(),
    };
    let result = if explicit {
        match Provider::parse(&req.preferred) {
            Some(p) => {
                let x = auto.attempt(p).await;
                x.res
                    .unwrap_or_else(|| empty(p.name(), x.failure.into_iter().collect()))
            }
            None => empty(
                &req.preferred,
                vec![failure(&req.preferred, "No lyrics found for this track")],
            ),
        }
    } else {
        auto.auto(&req.enabled).await
    };
    auto.lock().done = true;
    let mut result = result;
    result.unreachable = !result.has_synced()
        && !result.has_text()
        && result
            .failures
            .as_ref()
            .is_some_and(|f| !f.is_empty() && f.iter().all(|f| f.unanswered));
    result
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;

    use super::*;
    use crate::lyrics::{line, Line};

    type Plan = Vec<(Provider, u64, Result<Option<LyricsResult>, String>)>;

    fn fake(plan: Plan) -> (Fetch, Arc<Mutex<Vec<Provider>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        let plan = Arc::new(plan);
        let fetch: Fetch = Arc::new(move |p| {
            log.lock().unwrap().push(p);
            let step = plan.iter().find(|(q, _, _)| *q == p).cloned();
            async move {
                let Some((_, ms, out)) = step else {
                    return Ok(None);
                };
                tokio::time::sleep(Duration::from_millis(ms)).await;
                out
            }
            .boxed()
        });
        (fetch, asked)
    }

    fn listener() -> (Notify, Arc<Mutex<Vec<LyricsResult>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        (Arc::new(move |r| log.lock().unwrap().push(r)), seen)
    }

    fn lines(words: &[&str]) -> Vec<Line> {
        words
            .iter()
            .enumerate()
            .map(|(i, w)| line(i as f64 * 4.0, w))
            .collect()
    }

    const A: [&str; 4] = ["line one", "line two", "line three", "line four"];
    const B: [&str; 4] = ["alpha", "beta", "gamma", "delta"];

    fn synced(p: Provider, words: &[&str]) -> Result<Option<LyricsResult>, String> {
        Ok(Some(LyricsResult::synced(p.name(), lines(words), Some(8))))
    }

    fn plain(p: Provider) -> Result<Option<LyricsResult>, String> {
        Ok(Some(LyricsResult::plain(
            p.name(),
            "line one\nline two".into(),
            Some(8),
        )))
    }

    fn req(order: &[Provider], upgrade: bool) -> Request {
        Request {
            preferred: "Auto".into(),
            enabled: order.to_vec(),
            order: order.to_vec(),
            upgrade,
            words: true,
            native: false,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_song_in_its_own_script_keeps_its_own_words() {
        let ja = ["夜の歌", "朝の歌", "昼の歌", "la la la"];
        let plan = || {
            vec![
                (Provider::Lrclib, 10, synced(Provider::Lrclib, &ja)),
                (Provider::Boidu, 20, synced(Provider::Boidu, &A)),
                (Provider::LyricsPlus, 20, synced(Provider::LyricsPlus, &A)),
            ]
        };
        for (native, winner) in [(true, "LRCLib"), (false, "Boidu")] {
            let req = Request {
                native,
                ..req(&boidu_first(), true)
            };
            let res = get_lyrics(fake(plan()).0, Some(listener().0), req).await;
            assert_eq!(res.provider, winner);
        }
    }

    fn boidu_first() -> Vec<Provider> {
        let mut order = Provider::ALL.to_vec();
        order.retain(|p| *p != Provider::Boidu);
        order.insert(0, Provider::Boidu);
        order
    }

    fn names(seen: &Mutex<Vec<LyricsResult>>, synced_only: bool) -> Vec<String> {
        seen.lock()
            .unwrap()
            .iter()
            .filter(|r| !synced_only || r.has_synced())
            .map(|r| r.provider.clone())
            .collect()
    }

    #[tokio::test(start_paused = true)]
    async fn no_answer_from_any_source_is_not_the_same_as_no_lyrics() {
        let two = [Provider::Lrclib, Provider::Genius];
        let offline = || {
            Err(format!(
                "{}: error sending request",
                crate::lyrics::http::NO_CONNECTION
            ))
        };
        let (fetch, _) = fake(vec![
            (Provider::Lrclib, 0, offline()),
            (Provider::Genius, 99_000, plain(Provider::Genius)),
        ]);
        let res = get_lyrics(fetch, None, req(&two, false)).await;
        assert!(
            res.unreachable && !res.has_text(),
            "brak połączenia i limit czasu"
        );
        let (fetch, _) = fake(vec![(Provider::Lrclib, 0, offline())]);
        let res = get_lyrics(fetch, None, req(&two, false)).await;
        assert!(!res.unreachable, "Genius odpowiedział, że tekstu nie ma");
        // LRCLib zgłasza brak wpisu jako błąd, ale to odpowiedź, nie awaria
        let (fetch, _) = fake(vec![
            (
                Provider::Lrclib,
                0,
                Err("No entry in the LRCLib database for this title/artist".into()),
            ),
            (Provider::Genius, 0, offline()),
        ]);
        let res = get_lyrics(fetch, None, req(&two, false)).await;
        assert!(!res.unreachable, "odpowiedź LRCLib rozstrzyga");
        let (fetch, _) = fake(vec![]);
        let res = get_lyrics(fetch, None, req(&[], false)).await;
        assert!(
            !res.unreachable,
            "wyłączone źródła to odpowiedź, nie awaria"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn lyrics_ovh_text_never_flashes_before_a_verified_match() {
        let (fetch, _) = fake(vec![
            (Provider::LyricsOvh, 0, plain(Provider::LyricsOvh)),
            (Provider::Lrclib, 40, synced(Provider::Lrclib, &A)),
            (
                Provider::Musixmatch,
                80,
                Err("Musixmatch site HTTP 503".into()),
            ),
            (Provider::Genius, 0, Err("Genius search HTTP 403".into())),
        ]);
        let (notify, seen) = listener();
        let res = get_lyrics(fetch, Some(notify), req(&Provider::ALL, true)).await;
        assert!(!names(&seen, false).contains(&"Lyrics.ovh".to_string()));
        assert_eq!(res.provider, "LRCLib");
        assert!(res.has_synced());
    }

    #[tokio::test(start_paused = true)]
    async fn shows_lrclib_first_and_switches_once_to_the_top_source() {
        let (fetch, _) = fake(vec![
            (Provider::Lrclib, 40, synced(Provider::Lrclib, &A)),
            (Provider::Boidu, 2000, synced(Provider::Boidu, &A)),
        ]);
        let (notify, seen) = listener();
        let res = get_lyrics(fetch, Some(notify), req(&boidu_first(), true)).await;
        assert_eq!(names(&seen, true), ["LRCLib", "Boidu"]);
        assert_eq!(res.provider, "Boidu");
        assert_eq!(res.upgraded_from.as_deref(), Some("LRCLib"));
    }

    #[tokio::test(start_paused = true)]
    async fn never_switches_down_to_a_lower_ranked_source() {
        let (fetch, _) = fake(vec![
            (Provider::Lrclib, 40, synced(Provider::Lrclib, &A)),
            (Provider::Boidu, 2000, synced(Provider::Boidu, &A)),
        ]);
        let (notify, seen) = listener();
        let res = get_lyrics(fetch, Some(notify), req(&Provider::ALL, true)).await;
        assert_eq!(names(&seen, true), ["LRCLib"]);
        assert_eq!(res.provider, "LRCLib");
    }

    #[tokio::test(start_paused = true)]
    async fn keeps_the_old_timing_without_a_listener_or_with_upgrades_off() {
        let plan = || {
            fake(vec![
                (Provider::Lrclib, 40, synced(Provider::Lrclib, &A)),
                (Provider::Boidu, 2000, synced(Provider::Boidu, &A)),
            ])
            .0
        };
        let res = get_lyrics(plan(), None, req(&boidu_first(), true)).await;
        assert_eq!(res.provider, "LRCLib");
        let (notify, seen) = listener();
        let res = get_lyrics(plan(), Some(notify), req(&boidu_first(), false)).await;
        assert!(names(&seen, true).is_empty());
        assert_eq!(res.provider, "LRCLib");
    }

    #[tokio::test(start_paused = true)]
    async fn skips_disabled_sources_and_asks_nobody_when_all_are_off() {
        let (fetch, asked) = fake(vec![(Provider::Lrclib, 10, synced(Provider::Lrclib, &A))]);
        let mut r = req(&Provider::ALL, true);
        r.enabled.retain(|p| *p != Provider::Boidu);
        get_lyrics(fetch.clone(), None, r).await;
        assert!(!asked.lock().unwrap().contains(&Provider::Boidu));
        asked.lock().unwrap().clear();
        let mut r = req(&Provider::ALL, true);
        r.enabled.clear();
        let res = get_lyrics(fetch, None, r).await;
        assert!(asked.lock().unwrap().is_empty());
        assert_eq!(res.failures.unwrap()[0].reason, ALL_OFF);
    }

    #[tokio::test(start_paused = true)]
    async fn a_second_wave_settles_sources_that_disagree() {
        let plan = || {
            fake(vec![
                (Provider::Musixmatch, 30, synced(Provider::Musixmatch, &B)),
                (Provider::Lrclib, 40, synced(Provider::Lrclib, &A)),
                (Provider::Netease, 100, synced(Provider::Netease, &A)),
            ])
        };
        let (fetch, asked) = plan();
        let res = get_lyrics(fetch, None, req(&Provider::ALL, true)).await;
        assert_eq!(res.provider, "LRCLib");
        assert!(asked.lock().unwrap().contains(&Provider::Netease));
        assert!(!asked.lock().unwrap().contains(&Provider::Genius));

        let (notify, seen) = listener();
        let res = get_lyrics(plan().0, Some(notify), req(&Provider::ALL, true)).await;
        assert_eq!(names(&seen, true), ["Musixmatch", "LRCLib"]);
        assert_eq!(res.upgraded_from.as_deref(), Some("Musixmatch"));
    }

    #[tokio::test(start_paused = true)]
    async fn agreeing_sources_skip_the_second_wave() {
        let (fetch, asked) = fake(vec![
            (Provider::Musixmatch, 30, synced(Provider::Musixmatch, &A)),
            (Provider::Lrclib, 40, synced(Provider::Lrclib, &A)),
        ]);
        let res = get_lyrics(fetch, None, req(&Provider::ALL, true)).await;
        assert_eq!(res.provider, "Musixmatch");
        assert!(!asked.lock().unwrap().contains(&Provider::Netease));
    }

    #[tokio::test(start_paused = true)]
    async fn a_miss_falls_back_to_plain_text_shown_early() {
        let (fetch, asked) = fake(vec![
            (Provider::YouTubeMusic, 50, plain(Provider::YouTubeMusic)),
            (Provider::Lrclib, 20_000, synced(Provider::Lrclib, &A)),
        ]);
        let (notify, seen) = listener();
        let res = get_lyrics(fetch, Some(notify), req(&Provider::ALL, true)).await;
        assert_eq!(res.provider, "YouTube Music");
        assert!(res.has_text());
        assert_eq!(names(&seen, false), ["YouTube Music"]);
        assert!(asked.lock().unwrap().contains(&Provider::Genius));
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_found_lists_every_failure_including_timeouts() {
        let (fetch, _) = fake(vec![(
            Provider::Lrclib,
            60_000,
            synced(Provider::Lrclib, &A),
        )]);
        let res = get_lyrics(fetch, None, req(&Provider::ALL, true)).await;
        assert_eq!(res.provider, "Auto");
        assert!(res.text.is_none());
        let failures = res.failures.unwrap();
        assert!(failures
            .iter()
            .any(|f| f.provider == "LRCLib" && f.reason == "LRCLib timed out after 10s"));
        assert!(failures.iter().any(|f| f.provider == "LyricsGenius"));
        assert!(!failures.iter().any(|f| f.provider == "Lyrics.ovh"));
    }

    #[tokio::test(start_paused = true)]
    async fn an_explicit_source_is_asked_alone() {
        let (fetch, asked) = fake(vec![(Provider::LyricsOvh, 0, plain(Provider::LyricsOvh))]);
        let mut r = req(&Provider::ALL, true);
        r.preferred = "Lyrics.ovh".into();
        assert_eq!(
            get_lyrics(fetch.clone(), None, r).await.provider,
            "Lyrics.ovh"
        );
        assert_eq!(*asked.lock().unwrap(), [Provider::LyricsOvh]);
        let mut r = req(&Provider::ALL, true);
        r.preferred = "Kugou".into();
        let res = get_lyrics(fetch, None, r).await;
        assert_eq!(res.provider, "Kugou");
        assert_eq!(
            res.failures.unwrap()[0].reason,
            "No lyrics found for this track"
        );
    }
}
