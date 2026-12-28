use super::*;

// dłuższej kolejki nikt nie przewinie, a każdy zapis stanu niesie ją całą
pub(super) const MAX_QUEUE: usize = 10_000;

#[derive(serde::Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct QueueEdit {
    pub base: u64,
    #[serde(default)]
    pub full: bool,
    #[serde(default)]
    pub start: usize,
    #[serde(default)]
    pub delete: usize,
    #[serde(default)]
    pub insert: Vec<Value>,
    pub index: Option<usize>,
}

/// Utwór kolejki bez pustych pól i odsłuchów strony listy: przy 10 000 utworów to ok. 15 MB mniej.
pub fn slim(t: Value) -> Value {
    // tytuł i wykonawca zostają nawet puste, bo pilot w przeglądarce czyta je bez sprawdzania
    let keep = |k: &str, v: &Value| {
        matches!(k, "title" | "artist") || k != "own" && !v.is_null() && v.as_str() != Some("")
    };
    match t {
        Value::Object(o) => {
            // mapa o dokładnym rozmiarze, bo rosnąca trzyma do dwóch razy więcej miejsca
            let mut m =
                serde_json::Map::with_capacity(o.iter().filter(|(k, v)| keep(k, v)).count());
            m.extend(o.into_iter().filter(|(k, v)| keep(k, v)));
            Value::Object(m)
        }
        t => t,
    }
}

pub(super) fn slim_all(queue: Vec<Value>) -> Vec<Value> {
    queue.into_iter().map(slim).collect()
}

/// Kolejność zmieniana bez drugiej kopii kolejki; `f` oddaje też miejsce utworu, który gra, i nie może wołać silnika.
pub fn reorder(f: impl FnOnce(Vec<Value>, usize) -> (Vec<Value>, usize)) {
    h(|h| {
        let i = index(&h.plan);
        let Value::Array(q) = h.plan["queue"].take() else {
            return;
        };
        let (q, i) = f(q, i);
        h.plan["queue"] = Value::from(q);
        h.plan["index"] = Value::from(i as u64);
        h.queue_rev += 1;
        h.fade_started_for = None;
        h.prefetched_for = None;
    });
    save_state();
}

/// Nowa zawartość kolejki; utwór na `i` to ten, który już gra.
pub fn reorder_queue(queue: Vec<Value>, i: usize) {
    let (queue, i) = around(queue, i);
    let queue = slim_all(queue);
    reorder(|_, _| (queue, i));
}

/// Indeks przychodzi tylko, gdy zmieniło go okno: przejście zrobione właśnie przez Rust nie może się cofnąć.
pub fn edit_queue(e: QueueEdit) -> Result<u64, u64> {
    let rev = h(|h| -> Result<u64, u64> {
        let (rev, reset) = apply_edit(&mut h.plan, &mut h.queue_rev, e)?;
        if reset {
            h.fade_started_for = None;
            h.prefetched_for = None;
            h.tail = None;
        }
        Ok(rev)
    })?;
    // zabity proces oddałby po starcie utwory, które ktoś właśnie usunął
    if is_headless() {
        save_state();
    }
    Ok(rev)
}

/// Najwyżej MAX_QUEUE utworów z `i` w środku i jego nowy numer; obcięty koniec zgubiłby utwór, który gra.
pub(super) fn around(mut q: Vec<Value>, i: usize) -> (Vec<Value>, usize) {
    if q.len() <= MAX_QUEUE {
        return (q, i);
    }
    crate::host::emit("zenith-queue-cut", MAX_QUEUE);
    let from = i.saturating_sub(MAX_QUEUE / 2).min(q.len() - MAX_QUEUE);
    q.drain(..from);
    q.truncate(MAX_QUEUE);
    (q, i - from)
}

/// Obecne miejsce utworu, który stał na `i`; ten sam utwór bywa w kolejce dwa razy, więc bliższe wygrywa.
pub(super) fn place_of(p: &Value, id: &str, i: usize) -> Option<usize> {
    let q = p["queue"].as_array()?;
    let same = |j: &usize| q[*j]["id"] == id;
    (0..q.len()).filter(same).min_by_key(|j| j.abs_diff(i))
}

/// Zwraca nową wersję i to, czy przygotowane przejście dotyczy już innego utworu.
pub fn apply_edit(plan: &mut Value, rev: &mut u64, e: QueueEdit) -> Result<(u64, bool), u64> {
    if !e.full && e.base != *rev {
        return Err(*rev);
    }
    if !plan.is_object() {
        *plan = Value::Object(Default::default());
    }
    if !plan["queue"].is_array() {
        plan["queue"] = Value::Array(Vec::new());
    }
    let cur = index(plan);
    let q = plan["queue"].as_array_mut().expect("ustawione wyżej");
    let touched = e.full || e.delete > 0 || !e.insert.is_empty();
    let mut i = cur;
    let insert = slim_all(e.insert);
    if e.full {
        *q = insert;
    } else if touched {
        let start = e.start.min(q.len());
        let end = start.saturating_add(e.delete).min(q.len());
        let added = insert.len();
        q.splice(start..end, insert);
        // wstawka przed bieżącym utworem przesuwa go, nawet gdy okno nie podało nowego indeksu
        if cur >= end {
            i = cur + added - (end - start);
        }
    }
    let i = e.index.unwrap_or(i).min(q.len().saturating_sub(1));
    let (kept, i) = around(std::mem::take(q), i);
    *q = kept;
    plan["index"] = Value::from(i as u64);
    plan["offset"] = Value::from(0u64);
    if touched {
        *rev += 1;
    }
    Ok((*rev, touched || i != cur))
}

pub(super) fn queue_len(p: &Value) -> usize {
    p["queue"].as_array().map(|a| a.len()).unwrap_or(0)
}

pub(super) fn index(p: &Value) -> usize {
    p["index"].as_u64().unwrap_or(0) as usize
}

pub(super) fn loop_mode(p: &Value) -> String {
    p["loopMode"].as_str().unwrap_or("off").to_string()
}

/// Co kończy się z bieżącym utworem; powtarzany w kółko nigdy nie kończy kolejki, więc liczy się jak ostatni.
fn end_of(p: &Value) -> plugins::End {
    let i = index(p);
    if loop_mode(p) == "one" || i + 1 >= queue_len(p) {
        return plugins::End::Queue;
    }
    match next_index(p).and_then(|n| one_album(&p["queue"][i], &p["queue"][n])) {
        Some(true) => plugins::End::Track,
        _ => plugins::End::Album,
    }
}

pub(super) fn end_here() -> plugins::End {
    h(|h| end_of(&h.plan))
}

/// Następny utwór jest z tego samego albumu, więc „po albumie” znaczy coś innego niż „po utworze”.
pub fn album_goes_on() -> bool {
    end_here() == plugins::End::Track
}

pub(super) fn next_index(p: &Value) -> Option<usize> {
    next_after(p, index(p))
}

pub(super) fn next_after(p: &Value, i: usize) -> Option<usize> {
    let n = queue_len(p);
    let from_start = if loop_mode(p) == "all" { 0..n } else { 0..0 };
    (i + 1..n).chain(from_start).find(|j| playable(p, *j))
}

/// W trybie „tylko pobrane” kolejka omija utwory, których nie ma na dysku.
fn playable(p: &Value, i: usize) -> bool {
    !p["queue"][i]["id"]
        .as_str()
        .is_some_and(crate::downloads::off_limits)
}

pub(super) fn prev_index(p: &Value) -> Option<usize> {
    let n = queue_len(p);
    let i = index(p);
    let from_end = if loop_mode(p) == "all" { 0..n } else { 0..0 };
    (0..i.min(n))
        .rev()
        .chain(from_end.rev())
        .find(|j| playable(p, *j))
}

/// Grający utwór trafia do historii dopiero, gdy ruszy następny.
pub(super) fn remember(played: &mut Vec<String>, last: &mut Option<String>, id: Option<String>) {
    if *last == id {
        return;
    }
    played.extend(std::mem::replace(last, id));
    // tyle wystarcza na długie cofanie, a historia nie rośnie przez całą sesję
    if played.len() > 100 {
        played.remove(0);
    }
}

/// Usuwa z kolejki utwory po bieżącym o podanych id; true, gdy coś ubyło.
pub(super) fn remove_ahead(plan: &mut Value, rev: &mut u64, ids: &[String]) -> bool {
    let cur = index(plan);
    let Some(q) = plan["queue"].as_array_mut() else {
        return false;
    };
    let (before, mut at) = (q.len(), 0);
    q.retain(|t| {
        at += 1;
        at <= cur + 1 || !ids.iter().any(|id| t["id"] == id.as_str())
    });
    let gone = q.len() < before;
    *rev += u64::from(gone);
    gone
}

/// Ostatnio grany utwór, który dalej jest w kolejce, a bez historii sąsiad.
pub(super) fn go_back(played: &mut Vec<String>, p: &Value) -> Option<usize> {
    let q = p["queue"].as_array()?;
    while let Some(id) = played.pop() {
        let at = q.iter().position(|t| t["id"] == id.as_str());
        if at.is_some_and(|i| i != index(p)) {
            return at;
        }
    }
    prev_index(p)
}

/// Najwyżej `n` utworów po bieżącym, bez bieżącego, gdy krótka kolejka się zapętla.
pub(super) fn ahead(p: &Value, n: usize) -> Vec<Value> {
    let cur = index(p);
    let next = std::iter::successors(next_after(p, cur), |i| next_after(p, *i));
    next.take(n)
        .take_while(|i| *i != cur)
        .map(|i| p["queue"][i].clone())
        .collect()
}

pub(super) fn track_id(p: &Value, i: usize) -> Option<String> {
    p["queue"][i]["id"].as_str().map(String::from)
}

/// Czy to jedno wydanie; None, gdy któryś utwór nie ma danych o albumie.
fn one_album(a: &Value, b: &Value) -> Option<bool> {
    let both = |k: &str| {
        let key = |t: &Value| t[k].as_str().filter(|s| !s.is_empty()).map(String::from);
        Some(key(a)? == key(b)?)
    };
    both("albumId").or_else(|| both("album"))
}

/// Z crossfade bez przerwy przechodzi tylko powtórka i album po kolei; utwory bez danych o albumie się przenikają.
pub fn stitched(p: &Value, a: usize, b: usize) -> bool {
    let q = &p["queue"];
    a == b || (p["shuffle"].as_bool() != Some(true) && one_album(&q[a], &q[b]) == Some(true))
}

/// Dwa utwory z kolejki na pewno z jednego wydania.
pub fn same_album(a: &str, b: &str) -> bool {
    h(|h| {
        let find = |id: &str| h.plan["queue"].as_array()?.iter().find(|t| t["id"] == id);
        find(a).zip(find(b)).and_then(|(a, b)| one_album(a, b)) == Some(true)
    })
}

/// Bieżący utwór bez kopiowania całej kolejki.
pub fn current_track() -> Value {
    h(|h| h.plan["queue"][index(&h.plan)].clone())
}

/// Stacja na żywo: nie ma czego przewijać ani skąd wznawiać.
pub(super) fn on_air() -> bool {
    current_track()["id"]
        .as_str()
        .is_some_and(crate::live::is_id)
}

pub fn plan_value(key: &str) -> Value {
    h(|h| h.plan[key].clone())
}

/// Kolejka i indeks bieżącego bez kopiowania (kolejka ma do 10 000 utworów); `f` nie może wołać silnika.
pub fn with_queue<R>(f: impl FnOnce(&[Value], usize) -> R) -> R {
    h(|h| {
        let q = h.plan["queue"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        f(q, index(&h.plan))
    })
}

/// Uzupełnia brakujące długości utworów w kolejce danymi z `known`.
pub fn set_lengths(known: &[Value]) {
    let any = h(|h| {
        let any = fill_lengths(&mut h.plan, known);
        h.queue_rev += u64::from(any);
        any
    });
    if any {
        save_state();
    }
}

pub(super) fn fill_lengths(plan: &mut Value, known: &[Value]) -> bool {
    let mut any = false;
    for t in plan["queue"].as_array_mut().into_iter().flatten() {
        if t["durationSec"].as_f64().unwrap_or(0.0) > 0.0 {
            continue;
        }
        let Some(k) = known.iter().find(|k| k["id"] == t["id"]) else {
            continue;
        };
        if k["durationSec"].as_f64().unwrap_or(0.0) > 0.0 {
            t["durationSec"] = k["durationSec"].clone();
            any = true;
        }
    }
    any
}

/// Jedno ustawienie planu bez ruszania kolejki.
pub fn set_plan_value(key: &str, v: Value) {
    if key == "plugins" {
        plugins::settings(&v);
    }
    h(|h| h.plan[key] = v);
    // przed wczytaniem zapisanej kolejki zapis nadpisałby ją pustą
    let kept = matches!(key, "radio" | "loopMode" | "shuffle" | "unshuffled");
    if kept && is_headless() && h(|h| queue_len(&h.plan)) > 0 {
        save_state();
    }
}

/// Numer bieżącego utworu i najwyżej `n` następnych, bez kopiowania całej kolejki.
pub fn upcoming(n: usize) -> (usize, Vec<Value>) {
    h(|h| {
        let i = index(&h.plan);
        let next = h.plan["queue"]
            .as_array()
            .map(|q| q.iter().skip(i + 1).take(n).cloned().collect())
            .unwrap_or_default();
        (i, next)
    })
}

/// Rośnie przy każdej zmianie kolejki, więc okno porównuje liczbę zamiast list.
pub fn queue_rev() -> u64 {
    h(|h| h.queue_rev)
}

// id chroni przed skokiem w zły utwór, gdy kolejka zmieniła się, zanim telefon dostał stan
pub fn jump_target(q: &[Value], at: Option<usize>, id: Option<&str>) -> Option<usize> {
    match (at, id) {
        (Some(i), Some(id)) if q.get(i).and_then(|t| t["id"].as_str()) == Some(id) => Some(i),
        (_, Some(id)) => q.iter().position(|t| t["id"].as_str() == Some(id)),
        (Some(i), None) => (i < q.len()).then_some(i),
        _ => None,
    }
}

// pusta kolejka nie ma „po bieżącym”, więc utwór staje się jedynym i zaczyna grać, jak w oknie
// jak w oknie: przywrócona kolejka bez wczytanego utworu dostaje dopisany utwór, zamiast zniknąć
pub fn insert_edit(plan: &Value, rev: u64, track: Value, next: bool) -> QueueEdit {
    let n = queue_len(plan);
    let after = (index(plan) + 1).min(n);
    // jak w oknie: dołożone grają przed resztą źródła, w kolejności dokładania
    let end = (after..n).find(|&i| plan["queue"][i]["added"] != true);
    QueueEdit {
        base: rev,
        full: false,
        start: if next { after } else { end.unwrap_or(n) },
        delete: 0,
        insert: vec![track],
        index: (n == 0).then_some(0),
    }
}

pub fn insert_track(t: &Value, next: bool) {
    // cały utwór, żeby kolejka znała długość, album i odcinek; brakujące rozmiary okładki biorą zwykłą
    let mut track = serde_json::json!({ "id": t["id"], "title": t["title"], "artist": t["artist"], "cover": t["cover"] });
    if let (Some(o), Some(src)) = (track.as_object_mut(), t.as_object()) {
        for (k, v) in src {
            o.entry(k.clone()).or_insert_with(|| v.clone());
        }
        for k in ["coverSmall", "coverLarge"] {
            if o.get(k).is_none_or(Value::is_null) {
                o.insert(k.into(), t["cover"].clone());
            }
        }
        o.insert("type".into(), "track".into());
        o.insert("added".into(), true.into());
        // dodany ręcznie to już nie propozycja autoodtwarzania, którą unshuffle by wyrzucił
        o.remove("similar");
        o.remove("suggested");
    }
    let (empty, ok) = h(|h| {
        let empty = queue_len(&h.plan) == 0;
        let e = insert_edit(&h.plan, h.queue_rev, track, next);
        let ok = apply_edit(&mut h.plan, &mut h.queue_rev, e).is_ok();
        if ok {
            h.fade_started_for = None;
            h.prefetched_for = None;
            h.tail = None;
        }
        (empty, ok)
    });
    save_state();
    if empty && ok {
        play_at(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_missing_length_is_filled_in_and_a_known_one_stays() {
        let mut plan =
            json!({ "queue": [{ "id": "a" }, { "id": "b", "durationSec": 10 }, { "id": "c" }] });
        let known = [
            json!({ "id": "a", "durationSec": 200 }),
            json!({ "id": "b", "durationSec": 99 }),
            json!({ "id": "c" }),
        ];
        assert!(fill_lengths(&mut plan, &known));
        assert_eq!(
            (
                &plan["queue"][0]["durationSec"],
                &plan["queue"][1]["durationSec"]
            ),
            (&json!(200), &json!(10))
        );
        assert!(!fill_lengths(&mut plan, &known));
    }

    #[test]
    fn an_album_ends_before_another_one_and_with_the_queue() {
        use plugins::End;
        let t = |album: &str| json!({ "id": "x", "albumId": album });
        let mut p = json!({ "queue": [t("a"), t("a"), t("b"), t(""), t("b")], "index": 0 });
        for (i, end) in [End::Track, End::Album, End::Album, End::Album, End::Queue]
            .into_iter()
            .enumerate()
        {
            p["index"] = i.into();
            assert_eq!(end_of(&p), end, "{i}");
        }
        p["index"] = 0.into();
        p["loopMode"] = "one".into();
        assert_eq!(end_of(&p), End::Queue);
    }

    #[test]
    fn one_album_needs_album_data_on_both_sides() {
        let a = json!({ "album": "X", "albumId": "1" });
        assert_eq!(
            one_album(&a, &json!({ "album": "Y", "albumId": "1" })),
            Some(true)
        );
        assert_eq!(one_album(&a, &json!({ "album": "X" })), Some(true));
        assert_eq!(one_album(&a, &json!({ "album": "Y" })), Some(false));
        assert_eq!(one_album(&a, &json!({ "albumId": "" })), None);
    }

    #[test]
    fn the_track_after_any_place_follows_the_loop_mode() {
        let plan = |mode: &str| json!({ "queue": [{ "id": "a" }, { "id": "b" }, { "id": "c" }], "index": 0, "loopMode": mode });
        assert_eq!(next_after(&plan("off"), 1), Some(2));
        assert_eq!(next_after(&plan("off"), 2), None);
        assert_eq!(next_after(&plan("all"), 2), Some(0));
        assert_eq!(next_after(&json!({ "queue": [] }), 0), None);
    }

    #[test]
    fn queue_tracks_lose_only_empty_fields() {
        let t = json!({ "id": "a", "artist": "", "cover": "", "note": null, "own": { "plays": 1 }, "explicit": false, "durationSec": 0.0 });
        assert_eq!(
            slim_all(vec![t]),
            [json!({ "id": "a", "artist": "", "explicit": false, "durationSec": 0.0 })]
        );
    }

    #[test]
    fn a_long_queue_keeps_the_song_that_plays() {
        let q: Vec<Value> = (0..12_000)
            .map(|i| json!({ "id": i.to_string() }))
            .collect();
        for (at, first) in [(3usize, 0usize), (11_000, 2_000), (6_000, 1_000)] {
            let (kept, i) = around(q.clone(), at);
            assert_eq!(
                (kept.len(), &kept[i]["id"]),
                (MAX_QUEUE, &json!(at.to_string()))
            );
            assert_eq!(kept[0]["id"], first.to_string());
        }
    }

    #[test]
    fn a_moved_song_is_found_at_its_nearest_place() {
        let p = json!({ "queue": [{ "id": "a" }, { "id": "b" }, { "id": "a" }, { "id": "c" }] });
        assert_eq!(place_of(&p, "a", 3), Some(2));
        assert_eq!(place_of(&p, "a", 0), Some(0));
        assert_eq!(place_of(&p, "x", 1), None);
    }

    #[test]
    fn explicit_tracks_leave_the_queue_only_ahead() {
        let q: Vec<Value> = ["a", "b", "a", "c"]
            .iter()
            .map(|i| serde_json::json!({ "id": i }))
            .collect();
        let mut p = serde_json::json!({ "queue": q, "index": 1 });
        let mut rev = 4;
        assert!(super::remove_ahead(
            &mut p,
            &mut rev,
            &["a".into(), "b".into()]
        ));
        let left: Vec<&str> = p["queue"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap())
            .collect();
        assert_eq!((left, rev), (vec!["a", "b", "c"], 5));
        assert!(!super::remove_ahead(&mut p, &mut rev, &["a".into()]));
        assert_eq!(rev, 5);
    }

    #[test]
    fn previous_goes_back_to_what_played_last() {
        let ids: Vec<Value> = ["a", "b", "c", "d"]
            .iter()
            .map(|i| serde_json::json!({ "id": i }))
            .collect();
        let mut p = serde_json::json!({ "queue": ids, "index": 0 });
        let (mut played, mut last) = (Vec::new(), None);
        super::remember(&mut played, &mut last, Some("a".into()));
        super::remember(&mut played, &mut last, Some("d".into()));
        super::remember(&mut played, &mut last, Some("d".into()));
        assert_eq!(played, ["a"]);
        p["index"] = 3.into();
        assert_eq!(super::go_back(&mut played, &p), Some(0));
        // historia zjedzona: zostaje sąsiad w kolejce
        assert_eq!(super::go_back(&mut played, &p), Some(2));
    }

    #[test]
    fn songs_ahead_stop_at_the_end_or_wrap_once() {
        let plan = |mode: &str, index: usize| json!({ "queue": [{ "id": "a" }, { "id": "b" }, { "id": "c" }], "index": index, "loopMode": mode });
        let ids = |p: Value, n| -> Vec<Value> {
            let next = ahead(&p, n).into_iter();
            next.map(|t| t["id"].clone()).collect()
        };
        assert_eq!(ids(plan("off", 0), 2), ["b", "c"]);
        assert_eq!(ids(plan("off", 2), 2), Vec::<Value>::new());
        assert_eq!(ids(plan("all", 2), 3), ["a", "b"]);
    }
}
