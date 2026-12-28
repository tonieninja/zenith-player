use super::*;

pub(super) static RADIO_BUSY: AtomicBool = AtomicBool::new(false);
pub(super) static RADIO_RETRY: AtomicU64 = AtomicU64::new(0);
// ktoś chce radia, a poprzednie pytanie jeszcze odczekuje odmowę
static RADIO_WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Ostatni utwór kolejki, przy którym ktoś kliknął „Następny”: radio, gdy przyjdzie, gra od razu.
static HURRY: Mutex<Option<String>> = Mutex::new(None);

fn hurry(id: Option<String>) -> Option<String> {
    std::mem::replace(&mut *HURRY.lock().unwrap_or_else(|p| p.into_inner()), id)
}

/// „Następny” bez następnego.
pub(super) fn next_from_radio() {
    hurry(h(|h| track_id(&h.plan, index(&h.plan))));
    extend_radio();
}

/// Bez okna nikt inny nie dociągnie radia: 2 utwory przed końcem Rust dokleja do 25 nowych z radia bieżącego.
pub(super) fn extend_radio() {
    if !engine().is_some_and(|e| e.live) || crate::together::guest() {
        hurry(None);
        return;
    }
    let (mut cfg, seed, wanted) = h(|h| {
        let i = index(&h.plan);
        let left = queue_len(&h.plan).saturating_sub(i + 1);
        let wanted = left <= 2 && h.plan["loopMode"] != "all" && h.plan["radio"].is_object();
        (h.plan["radio"].clone(), h.plan["queue"][i].clone(), wanted)
    });
    let Some(id) = seed["id"].as_str().map(str::to_string) else {
        return;
    };
    // po utworze czy po kolejce i tak stajemy, a dopięte radio odsunęłoby koniec kolejki
    if !wanted || plugins::sleep_holds(plugins::End::Queue) {
        hurry(None);
        return;
    }
    if RADIO_BUSY.swap(true, Ordering::SeqCst) {
        return RADIO_WAKE.notify_one();
    }
    // język okna mógł się zmienić, odkąd radio trafiło do kolejki
    cfg["lang"] = crate::innertube::native_lang().into();
    crate::rt::spawn(async move {
        let picked = match radio_after(&id, &seed, &cfg).await {
            Ok(picked) => {
                RADIO_RETRY.store(0, Ordering::SeqCst);
                picked
            }
            // bez ponowienia odmowa YouTube lub brak sieci zatrzymałyby granie na końcu kolejki na dobre
            Err(e) => {
                hurry(None);
                let wait = 30u64 << RADIO_RETRY.fetch_add(1, Ordering::SeqCst).min(4);
                crate::diag::warn(format!(
                    "[zaudio] headless: radio failed ({e}), retry in {wait}s"
                ));
                // nowo wybrany utwór pyta od razu, a nie dopiero po czekaniu za poprzedni
                let other = async {
                    while h(|h| track_id(&h.plan, index(&h.plan))).as_ref() == Some(&id) {
                        RADIO_WAKE.notified().await;
                    }
                };
                let _ = tokio::time::timeout(Duration::from_secs(wait), other).await;
                RADIO_BUSY.store(false, Ordering::SeqCst);
                if is_headless() {
                    extend_radio();
                }
                return;
            }
        };
        RADIO_BUSY.store(false, Ordering::SeqCst);
        let added = h(|h| {
            let (at, was_last) = append_radio(&mut h.plan, &mut h.queue_rev, &id, picked)?;
            if was_last {
                h.fade_started_for = None;
                h.prefetched_for = None;
                h.tail = None;
            }
            was_last.then_some(at)
        });
        save_state();
        // kolejka skończyła się w trakcie pobierania, więc gra pierwszy doklejony
        let hurried = hurry(None).as_ref() == Some(&id);
        if let Some(at) = added {
            if hurried || snapshot().ended {
                spawn_once(start_index(at, 0.0, None));
            }
        }
        // utwór wybrany w trakcie pytania o poprzedni trafił na zajęte radio
        if is_headless() && h(|h| track_id(&h.plan, index(&h.plan))).as_ref() != Some(&id) {
            extend_radio();
        }
    });
}

/// Kolejka skrócona albo radio włączone w ostatnim utworze: pytanie pod jego koniec, raz na taki stan kolejki.
pub(super) fn late_radio() {
    static ASKED: Mutex<(u64, usize)> = Mutex::new((u64::MAX, 0));
    let here = h(|h| (h.queue_rev, index(&h.plan)));
    let was = std::mem::replace(&mut *ASKED.lock().unwrap_or_else(|p| p.into_inner()), here);
    if is_headless() && was != here {
        extend_radio();
    }
}

/// Do 25 następnych utworów. Plik z dysku nie ma radia, więc gra radio tej samej piosenki z YouTube Music;
/// bez pewnego trafienia nic.
async fn radio_after(id: &str, seed: &Value, cfg: &Value) -> Result<Vec<Value>, String> {
    // stacja na żywo się nie kończy, więc nie ma czego dokładać
    if crate::live::is_id(id) {
        return Ok(Vec::new());
    }
    let mut id = id.to_string();
    if crate::local_files::is_local_id(&id) || crate::spotify_catalog::is_id(&id) {
        let Ok(song) = serde_json::from_value::<crate::spotify_api::Song>(seed.clone()) else {
            return Ok(Vec::new());
        };
        let (sure, _) = crate::innertube::find_on_youtube_native(song).await?;
        match sure.as_ref().and_then(|t| t["id"].as_str()) {
            Some(twin) => id = twin.into(),
            None => return Ok(Vec::new()),
        }
    }
    let picked = filtered(seed, crate::innertube::radio_for(&id, cfg).await?, cfg).await;
    // radio puste albo złożone z tego, co już grało, zatrzymałoby kolejkę
    if picked.is_empty() {
        let more = crate::innertube::songs_like(&id, cfg).await?;
        return Ok(filtered(seed, more, cfg).await);
    }
    Ok(picked)
}

async fn filtered(seed: &Value, found: Vec<Value>, cfg: &Value) -> Vec<Value> {
    let picked = smart_pick(seed, found, cfg);
    // filtrów nie ma w planie, więc silnik czyta je z ustawień
    let native = crate::native_audio::is_headless();
    if cfg["hideExplicit"] == true || (native && crate::filters::hide_explicit()) {
        return crate::innertube::without_explicit(picked).await;
    }
    picked
}

/// Do 25 utworów podobnych do `seed`, których nie ma w kolejce.
pub async fn similar_to(seed: Value, lang: String) -> Result<Vec<Value>, String> {
    let cfg = serde_json::json!({ "lang": lang });
    let id = seed["id"].as_str().unwrap_or_default();
    radio_after(id, &seed, &cfg).await
}

// ten sam ranking co w oknie: bez remiksów tej samej piosenki, świeżo granych i blokowanych wykonawców
pub(super) fn smart_pick(seed: &Value, found: Vec<Value>, cfg: &Value) -> Vec<Value> {
    let cand = |t: &Value| crate::db::Cand {
        id: t["id"].as_str().unwrap_or("").into(),
        title: t["title"].as_str().unwrap_or("").into(),
        artist: t["artist"].as_str().unwrap_or("").into(),
    };
    let exclude: Vec<String> = h(|h| {
        let q = h.plan["queue"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        q.iter()
            .skip(q.len().saturating_sub(200))
            .filter_map(|t| t["id"].as_str().map(str::to_string))
            .collect()
    });
    let mut blocked: Vec<String> =
        serde_json::from_value(cfg["blocked"].clone()).unwrap_or_default();
    if crate::native_audio::is_headless() && crate::prefs::plugin_on("block-artists") {
        blocked.extend(crate::filters::blocked());
    }
    let ids = crate::db::smart_queue(
        cand(seed),
        found.iter().map(cand).collect(),
        exclude,
        blocked,
        25,
    );
    ids.iter()
        .filter_map(|id| found.iter().find(|t| t["id"] == id.as_str()).cloned())
        .collect()
}

/// Indeks pierwszego doklejonego i to, czy bieżący był ostatni; inna kolejka w międzyczasie nic nie dostaje.
pub fn append_radio(
    plan: &mut Value,
    rev: &mut u64,
    seed: &str,
    more: Vec<Value>,
) -> Option<(usize, bool)> {
    let q = plan["queue"].as_array()?;
    if !q.iter().any(|t| t["id"] == seed) {
        return None;
    }
    let fresh: Vec<Value> = more
        .into_iter()
        .filter(|t| !q.iter().any(|x| x["id"] == t["id"]))
        .take(25)
        .map(|mut t| {
            t["similar"] = true.into();
            t
        })
        .collect();
    let n = q.len();
    if fresh.is_empty() {
        return None;
    }
    let was_last = index(plan) + 1 >= n;
    let e = QueueEdit {
        base: *rev,
        full: false,
        start: n,
        delete: 0,
        insert: fresh,
        index: None,
    };
    apply_edit(plan, rev, e).ok()?;
    Some((n, was_last))
}
