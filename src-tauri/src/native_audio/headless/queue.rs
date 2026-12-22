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

/// Indeks przychodzi tylko, gdy zmieniło go okno: przejście zrobione właśnie przez Rust nie może się cofnąć.
pub fn edit_queue(e: QueueEdit) -> Result<u64, u64> {
    h(|h| {
        let (rev, reset) = apply_edit(&mut h.plan, &mut h.queue_rev, e)?;
        if reset {
            h.fade_started_for = None;
            h.prefetched_for = None;
            h.tail = None;
        }
        Ok(rev)
    })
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
    if e.full {
        *q = e.insert;
    } else if touched {
        let start = e.start.min(q.len());
        let end = start.saturating_add(e.delete).min(q.len());
        let added = e.insert.len();
        q.splice(start..end, e.insert);
        // wstawka przed bieżącym utworem przesuwa go, nawet gdy okno nie podało nowego indeksu
        if cur >= end {
            i = cur + added - (end - start);
        }
    }
    q.truncate(MAX_QUEUE);
    let i = e.index.unwrap_or(i).min(q.len().saturating_sub(1));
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

/// Ostatni utwór kolejki dla „stop po kolejce”; powtarzany w kółko utwór też nigdy jej nie kończy.
pub(super) fn at_queue_end() -> bool {
    h(|h| loop_mode(&h.plan) == "one" || index(&h.plan) + 1 >= queue_len(&h.plan))
}

pub(super) fn next_index(p: &Value) -> Option<usize> {
    next_after(p, index(p))
}

pub(super) fn next_after(p: &Value, i: usize) -> Option<usize> {
    let n = queue_len(p);
    if i + 1 < n {
        Some(i + 1)
    } else if loop_mode(p) == "all" && n > 0 {
        Some(0)
    } else {
        None
    }
}

pub(super) fn prev_index(p: &Value) -> Option<usize> {
    let n = queue_len(p);
    let i = index(p);
    if i > 0 {
        Some(i - 1)
    } else if loop_mode(p) == "all" && n > 0 {
        Some(n - 1)
    } else {
        None
    }
}

/// Id najwyżej `n` utworów po bieżącym, bez bieżącego, gdy krótka kolejka się zapętla.
pub(super) fn ahead(p: &Value, n: usize) -> Vec<String> {
    let cur = index(p);
    let next = std::iter::successors(next_after(p, cur), |i| next_after(p, *i));
    next.take(n)
        .take_while(|i| *i != cur)
        .filter_map(|i| track_id(p, i))
        .collect()
}

pub(super) fn track_id(p: &Value, i: usize) -> Option<String> {
    p["queue"][i]["id"].as_str().map(String::from)
}

/// Utwory na pewno z różnych wydań; bez danych o albumie zostaje gapless, jak przed tym sprawdzeniem.
pub fn other_album(a: &Value, b: &Value) -> bool {
    let key = |t: &Value, k: &str| t[k].as_str().filter(|s| !s.is_empty()).map(String::from);
    match (key(a, "albumId"), key(b, "albumId")) {
        (Some(x), Some(y)) => x != y,
        _ => matches!((key(a, "album"), key(b, "album")), (Some(x), Some(y)) if x != y),
    }
}

/// Bieżący utwór bez kopiowania całej kolejki.
pub fn current_track() -> Value {
    h(|h| h.plan["queue"][index(&h.plan)].clone())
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

/// Jedno ustawienie planu bez ruszania kolejki; okno natywne nie wysyła całego planu jak webowe.
pub fn set_plan_value(key: &str, v: Value) {
    h(|h| h.plan[key] = v);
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
        // insertAdded: dodany ręcznie to już nie propozycja autoodtwarzania, którą unshuffle by wyrzucił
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
    fn songs_ahead_stop_at_the_end_or_wrap_once() {
        let plan = |mode: &str, index: usize| json!({ "queue": [{ "id": "a" }, { "id": "b" }, { "id": "c" }], "index": index, "loopMode": mode });
        assert_eq!(ahead(&plan("off", 0), 2), ["b", "c"]);
        assert_eq!(ahead(&plan("off", 2), 2), Vec::<String>::new());
        assert_eq!(ahead(&plan("all", 2), 3), ["a", "b"]);
    }
}
