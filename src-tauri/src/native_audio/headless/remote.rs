use super::*;

/// Stan dla pilota w telefonie, gdy okna nie ma: ten sam kształt, który wysyła okno.
pub fn remote_state() -> Value {
    let mut v = h(|h| remote_view(&h.plan));
    if let Some(c) = crate::cast::live() {
        v["isPlaying"] = (c.player == "PLAYING" || c.player == "BUFFERING").into();
        v["position"] = c.time.into();
        v["duration"] = c.duration.into();
        v["volume"] = c.volume.into();
        v["muted"] = c.muted.into();
        v["sleepLeft"] = plugins::sleep_left().into();
        return v;
    }
    let s = snapshot();
    v["isPlaying"] = (!s.paused && s.has_source).into();
    v["position"] = shown_position(&s).into();
    v["duration"] = s.d.unwrap_or(0.0).into();
    v["volume"] = with(|st| st.master).unwrap_or(0.8).into();
    v["muted"] = s.muted.into();
    v["sleepLeft"] = plugins::sleep_left().into();
    v
}

/// Głośność z suwaka: wyciszenie to zero, a przy przesyłaniu liczy się telewizor.
pub(super) fn shown_volume() -> f64 {
    let (v, muted) = match crate::cast::live() {
        Some(c) => (c.volume, c.muted),
        None => with(|st| (st.master, st.muted)).unwrap_or((0.8, false)),
    };
    if muted {
        0.0
    } else {
        v
    }
}

/// Bieżący utwór, kilka następnych i sekunda do przekazania na inny komputer; None, gdy kolejka jest pusta.
pub fn handoff_view(next: usize) -> Option<Value> {
    let (track, rest) = h(|h| {
        let q = h.plan["queue"].as_array()?;
        let i = index(&h.plan);
        let rest: Vec<Value> = q.iter().skip(i + 1).take(next * 2).cloned().collect();
        Some((q.get(i)?.clone(), rest))
    })?;
    let st = remote_state();
    Some(serde_json::json!({ "track": track, "next": rest, "position": st["position"] }))
}

/// Część z planu: bieżący utwór z dużą okładką i okno 300 utworów kolejki wokół niego, jak w oknie.
pub fn remote_view(plan: &Value) -> Value {
    let small = |t: &Value| {
        let cover = t["coverSmall"].as_str().or(t["cover"].as_str());
        serde_json::json!({ "id": t["id"], "title": t["title"], "artist": t["artist"], "cover": cover.unwrap_or("") })
    };
    let q = plan["queue"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let i = index(plan);
    let start = if q.len() > 300 {
        i.saturating_sub(50).min(q.len() - 300)
    } else {
        0
    };
    let track = q.get(i).filter(|t| t.is_object()).map(|t| {
        let mut r = small(t);
        r["cover"] = t["coverLarge"]
            .as_str()
            .or(t["cover"].as_str())
            .unwrap_or("")
            .into();
        r
    });
    serde_json::json!({
        "type": "state",
        "track": track,
        "isPlaying": false,
        "position": 0.0,
        "duration": 0.0,
        "volume": 0.8,
        "muted": false,
        "liked": false,
        "shuffle": plan["shuffle"].as_bool().unwrap_or(false),
        "queue": q.iter().skip(start).take(300).map(small).collect::<Vec<_>>(),
        "queueOffset": start,
        "queueIndex": i,
        "sleepLeft": 0,
    })
}

/// Stan dla lokalnego API: utwór z planu i zegar silnika, z oknem i bez niego.
pub fn api_state() -> Value {
    let (track, i, n) = h(|h| {
        let i = index(&h.plan);
        (h.plan["queue"][i].clone(), i, queue_len(&h.plan))
    });
    let s = shown_snapshot();
    let tv = crate::cast::live().map(|c| (c.volume, c.muted));
    let (volume, muted) = tv.unwrap_or_else(|| (master_volume(), s.muted));
    let cover = track["coverLarge"].as_str().or(track["cover"].as_str());
    serde_json::json!({
        "track": track.is_object().then(|| serde_json::json!({
            "id": track["id"], "title": track["title"], "artist": track["artist"],
            "album": track["album"], "cover": cover,
        })),
        "position": shown_position(&s),
        "duration": s.d,
        "playing": !s.paused && s.has_source,
        "muted": muted,
        "volume": volume,
        "index": i,
        "queueLength": n,
    })
}

/// Komendy pilota, wtyczek i lokalnego API bez okna; polubienie, tasowanie i „graj teraz” potrzebują okna, więc false.
pub fn api_command(c: &Value) -> bool {
    let v = c["value"].as_f64().unwrap_or(0.0);
    let paused = match crate::cast::live() {
        Some(c) => c.player != "PLAYING" && c.player != "BUFFERING",
        None => snapshot().paused,
    };
    match c["cmd"].as_str().unwrap_or("") {
        "toggle" => action("toggle-play"),
        "play" | "pause" => {
            if paused == (c["cmd"] == "play") {
                action("toggle-play");
            }
        }
        "next" => action("next"),
        "prev" => action("prev"),
        "mute" => action("mute"),
        "seek" if crate::cast::live().is_some() => action(&format!("seek:{v}")),
        "seek" => seek_to(snapshot().d.map_or(v, |d| v.min(d))),
        "volume" => action(&format!("volume:{v}")),
        "loop" => {
            let next = match h(|h| h.plan["loopMode"].as_str().map(str::to_string)).as_deref() {
                Some("all") => "one",
                Some("one") => "off",
                _ => "all",
            };
            action(&format!("loop:{next}"));
        }
        "jump" => {
            let at = c["index"].as_u64().map(|i| i as usize);
            let i = h(|h| jump_target(h.plan["queue"].as_array()?, at, c["id"].as_str()));
            if let Some(i) = i {
                play_at(i);
            }
        }
        "addTrack" | "playNextTrack" => insert_track(&c["track"], c["cmd"] == "playNextTrack"),
        _ => return false,
    }
    // bez odpowiedzi od razu: telewizor wykona skok za chwilę, a stan sprzed niego cofnąłby suwak w telefonie
    true
}

// pasek i tekst w mini liczą czas od ostatniego wpisu, więc po skoku muszą go dostać od razu
pub(super) fn seek_to(t: f64) {
    if on_air() {
        return;
    }
    // w decku siedzi jeszcze poprzedni utwór, a wybrany ruszy od tej sekundy, gdy przyjdzie jego strumień
    if starting().is_some() {
        set_starting(Some(t));
        return announce(true);
    }
    plugins::on_seek(t);
    // po starcie nie ma jeszcze źródła do przewinięcia, a granie rusza od resume
    if !snapshot().has_source {
        h(|h| {
            if !h.busy {
                h.resume = Some(t);
            }
        });
    }
    run_cmd(Cmd::Seek { t });
    save_state();
    announce(!snapshot().paused);
}
