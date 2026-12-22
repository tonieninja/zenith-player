// Okno „Radio z kilku wykonawców” (ArtistRadioDialog.tsx); samą listę `mix:radio:…` układa recs.rs.
use crate::covers::{self, Size};
use crate::recs::{radio_id, MAX_SEEDS};
use crate::ui::{AppWindow, Keys, RadioHit, RadioMany};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use zenith_player_lib::{self as zp, cover_cache, innertube};

// filtr wyszukiwania YouTube Music „Wykonawcy”
const ARTISTS_PARAMS: &str = "EgWKAQIgAWoKEAMQBBAJEAoQBQ==";
const HITS: usize = 6;

#[derive(Default)]
struct St {
    seeds: Vec<Value>,
    found: Vec<Value>,
    // pokazane z `found`: bez wybranych, najwyżej sześciu
    shown: Vec<Value>,
    gen: u64,
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
    static HIT_ROWS: Rc<VecModel<RadioHit>> = Rc::default();
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

/// Otwiera okno z wybranymi `seeds`: strona wykonawcy podaje siebie, paleta zaczyna od pustej listy.
pub fn open(w: &AppWindow, seeds: Vec<Value>) {
    ST.with(|st| {
        let mut st = st.borrow_mut();
        *st = St { seeds, gen: st.gen + 1, ..St::default() };
    });
    let r = w.global::<RadioMany>();
    r.set_query(SharedString::new());
    r.set_known(1);
    r.set_varied(1);
    render(w);
    r.set_open(true);
}

fn close(w: &AppWindow) {
    ST.with(|st| {
        let mut st = st.borrow_mut();
        *st = St { gen: st.gen + 1, ..St::default() };
    });
    HIT_ROWS.with(|m| m.set_vec(Vec::new()));
    w.global::<RadioMany>().set_open(false);
    let keys = w.global::<Keys>();
    keys.set_home_rev(keys.get_home_rev() + 1);
}

fn picks(found: &[Value], seeds: &[Value]) -> Vec<Value> {
    let free = |f: &&Value| f["type"] == "artist" && !seeds.iter().any(|x| x["id"] == f["id"]);
    found.iter().filter(free).take(HITS).cloned().collect()
}

fn render(w: &AppWindow) {
    let (names, shown, full) = ST.with(|st| {
        let mut st = st.borrow_mut();
        st.shown = picks(&st.found, &st.seeds);
        let names: Vec<SharedString> = st.seeds.iter().map(|x| s(x, "title").into()).collect();
        (names, st.shown.clone(), st.seeds.len() >= MAX_SEEDS)
    });
    let r = w.global::<RadioMany>();
    r.set_seeds(ModelRc::new(VecModel::from(names)));
    r.set_full(full);
    HIT_ROWS.with(|m| {
        m.set_vec(shown.iter().map(|h| RadioHit { title: s(h, "title").into(), ..RadioHit::default() }).collect::<Vec<_>>());
        r.set_hits(ModelRc::from(m.clone()));
    });
    let px = (40.0 * w.window().scale_factor()).round() as u32;
    for h in shown {
        let url = covers::url(&h, Size::Small);
        if url.is_empty() {
            continue;
        }
        zp::rt::spawn(async move {
            let bytes = cover_cache::get(covers::cache_px(px), url).await.ok();
            let Some(buf) = zp::rt::spawn_blocking(move || covers::fit(&bytes?, px, px, 1.0)).await.ok().flatten() else {
                return;
            };
            let _ = slint::invoke_from_event_loop(move || {
                let at = ST.with(|st| st.borrow().shown.iter().position(|x| x["id"] == h["id"]));
                HIT_ROWS.with(|m| {
                    if let Some((i, mut row)) = at.and_then(|i| Some((i, m.row_data(i)?))) {
                        row.cover = Image::from_rgb8(buf);
                        row.has_cover = true;
                        m.set_row_data(i, row);
                    }
                });
            });
        });
    }
}

/// Zapytanie 250 ms po ostatniej literze; puste pole od razu chowa wyniki.
fn typed(w: &AppWindow) {
    let query = w.global::<RadioMany>().get_query().trim().to_string();
    let gen = ST.with(|st| {
        let mut st = st.borrow_mut();
        st.gen += 1;
        st.gen
    });
    if query.is_empty() {
        ST.with(|st| st.borrow_mut().found.clear());
        return render(w);
    }
    let live = move || ST.with(|st| st.borrow().gen) == gen;
    let weak = w.as_weak();
    slint::Timer::single_shot(Duration::from_millis(250), move || {
        if !live() {
            return;
        }
        let task = zp::rt::spawn(innertube::search_filter_native(query, ARTISTS_PARAMS.into(), None));
        let _ = slint::spawn_local(async move {
            let page = task.await.ok().and_then(Result::ok).unwrap_or_default();
            let Some(w) = weak.upgrade().filter(|_| live()) else { return };
            ST.with(|st| st.borrow_mut().found = page["items"].as_array().cloned().unwrap_or_default());
            render(&w);
        });
    });
}

fn card(seeds: &[Value], known: usize, varied: usize, label: &str) -> Value {
    let ids: Vec<String> = seeds.iter().map(|x| s(x, "id")).collect();
    let names: Vec<String> = seeds.iter().map(|x| s(x, "title")).collect();
    json!({ "id": radio_id(&ids, known, varied), "type": "playlist", "title": format!("{label}: {}", names.join(", ")),
        "artist": "", "cover": seeds[0]["cover"] })
}

pub fn install(w: &AppWindow) {
    let r = w.global::<RadioMany>();
    let on = |f: fn(&AppWindow)| {
        let weak = w.as_weak();
        move || {
            if let Some(w) = weak.upgrade() {
                f(&w);
            }
        }
    };
    r.on_close(on(close));
    r.on_typed(on(typed));
    r.on_start(on(|w| {
        let seeds = ST.with(|st| st.borrow().seeds.clone());
        if seeds.is_empty() {
            return;
        }
        let r = w.global::<RadioMany>();
        let (known, varied) = (r.get_known().clamp(0, 2) as usize, r.get_varied().clamp(0, 2) as usize);
        close(w);
        crate::play::collection(card(&seeds, known, varied, zp::i18n::current().get("artistRadio")), false);
    }));
    let weak = w.as_weak();
    r.on_add(move |i| {
        let Some(w) = weak.upgrade() else { return };
        ST.with(|st| {
            let mut st = st.borrow_mut();
            if let Some(a) = st.shown.get(i as usize).cloned() {
                st.seeds.push(a);
            }
            st.found.clear();
            st.gen += 1;
        });
        w.global::<RadioMany>().set_query(SharedString::new());
        render(&w);
    });
    let weak = w.as_weak();
    r.on_remove(move |i| {
        let Some(w) = weak.upgrade() else { return };
        ST.with(|st| {
            let mut st = st.borrow_mut();
            if (i as usize) < st.seeds.len() {
                st.seeds.remove(i as usize);
            }
        });
        render(&w);
    });
    let weak = w.as_weak();
    r.on_set_known(move |i| {
        if let Some(w) = weak.upgrade() {
            w.global::<RadioMany>().set_known(i);
        }
    });
    let weak = w.as_weak();
    r.on_set_varied(move |i| {
        if let Some(w) = weak.upgrade() {
            w.global::<RadioMany>().set_varied(i);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hits_skip_chosen_artists_and_other_kinds() {
        let a = |id: &str, kind: &str| json!({ "id": id, "type": kind, "title": id, "cover": "c" });
        let found: Vec<Value> = (0..9).map(|i| a(&format!("UC{i}"), "artist")).chain([a("x", "album")]).collect();
        let got = picks(&found, &[a("UC1", "artist")]);
        assert_eq!(got.len(), HITS);
        assert!(got.iter().all(|x| x["id"] != "UC1" && x["type"] == "artist"));
        let radio = card(&found[..2], 0, 2, "Radio");
        assert_eq!((s(&radio, "id"), s(&radio, "title")), ("mix:radio:02:UC0,UC1".into(), "Radio: UC0, UC1".into()));
    }
}
