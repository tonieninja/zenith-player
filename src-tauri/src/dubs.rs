//! Filmy z kilkoma ścieżkami dźwięku (dubbing): jakie mają języki i który wybrał słuchacz.
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::Value;

const KEY: &str = "zenith_dubs";
const KEPT: usize = 100;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dub {
    /// Kod języka i rodzaj ścieżki, np. `pl.3`.
    pub id: String,
    pub name: String,
    pub original: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Film {
    id: String,
    dubs: Vec<Dub>,
    chosen: Option<String>,
}

static FILMS: Mutex<Option<Vec<Film>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Vec<Film>) -> R) -> R {
    let mut g = FILMS.lock().unwrap_or_else(|p| p.into_inner());
    f(g.get_or_insert_with(|| {
        crate::prefs::value(KEY)
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }))
}

fn save(films: &[Film]) {
    // prywatna sesja nie zostawia listy oglądanych filmów
    if crate::native_audio::is_private() {
        return;
    }
    if let Ok(s) = serde_json::to_string(films) {
        crate::prefs::put_later(KEY, s);
    }
}

fn parse(data: &Value) -> Vec<Dub> {
    let mut out: Vec<Dub> = Vec::new();
    let formats = data.pointer("/streamingData/adaptiveFormats");
    for t in formats.and_then(Value::as_array).into_iter().flatten() {
        let t = &t["audioTrack"];
        let (Some(id), Some(name)) = (t["id"].as_str(), t["displayName"].as_str()) else {
            continue;
        };
        if !out.iter().any(|d| d.id == id) {
            out.push(Dub {
                id: id.into(),
                name: name.into(),
                original: t["audioIsDefault"] == true,
            });
        }
    }
    if out.len() < 2 {
        out.clear();
    }
    out
}

/// Zapamiętuje ścieżki z odpowiedzi odtwarzacza; zwykły utwór ma jedną i nic nie zapisuje.
pub(crate) fn note(video_id: &str, data: &Value) {
    let dubs = parse(data);
    if dubs.is_empty() {
        return;
    }
    with(|all| {
        let old = all.iter().position(|f| f.id == video_id);
        if old.is_some_and(|i| all[i].dubs == dubs) {
            return;
        }
        let chosen = old.and_then(|i| all.remove(i).chosen);
        let id = video_id.into();
        all.push(Film { id, dubs, chosen });
        let extra = all.len().saturating_sub(KEPT);
        all.drain(..extra);
        save(all);
    });
}

fn film(video_id: &str) -> Option<Film> {
    with(|all| all.iter().find(|f| f.id == video_id).cloned())
}

/// Ścieżki filmu i wybrana z nich; pusta lista, gdy jest tylko jedna.
pub fn of(video_id: &str) -> (Vec<Dub>, Option<String>) {
    film(video_id).map_or_else(Default::default, |f| (f.dubs, f.chosen))
}

pub(crate) fn chosen(video_id: &str) -> Option<String> {
    film(video_id)?.chosen
}

pub(crate) fn choose(video_id: &str, dub: &str) {
    with(|all| {
        if let Some(f) = all.iter_mut().find(|f| f.id == video_id) {
            let other = f.dubs.iter().any(|d| d.id == dub && !d.original);
            f.chosen = other.then(|| dub.to_string());
            save(all);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_film_with_many_languages_has_a_list() {
        let f = |id: &str, name: &str, main: bool| json!({ "audioTrack": { "id": id, "displayName": name, "audioIsDefault": main } });
        let data = |f: Value| json!({ "streamingData": { "adaptiveFormats": f } });
        let two = [
            f("pl.3", "Polish", false),
            f("en-US.4", "English original", true),
        ];
        let got = parse(&data(json!([two[0], two[0], two[1], { "itag": 160 }])));
        let ids: Vec<_> = got.iter().map(|d| (d.id.as_str(), d.original)).collect();
        assert_eq!(ids, [("pl.3", false), ("en-US.4", true)]);
        assert!(parse(&data(json!([two[1], two[1]]))).is_empty());
        assert!(parse(&json!({})).is_empty());
    }
}
