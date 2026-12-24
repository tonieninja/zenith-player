// Własne wtyczki w Ustawieniach → Dodatki; kod działa w piaskownicy js_box po stronie silnika.
use crate::ui::SetRow;
use serde_json::Value;
use std::cell::RefCell;
use std::time::Duration;
use zenith_player_lib::{self as zp};

#[derive(Default)]
struct St {
    list: Option<Vec<Value>>,
    // błąd ładowania pojawia się dopiero w silniku, więc lista starsza niż 5 s jest czytana od nowa przy rysowaniu
    loaded: Option<std::time::Instant>,
    error: String,
    loading: bool,
    // usunięcie kasuje folder razem z danymi wtyczki bez cofnięcia, więc pierwszy klik tylko uzbraja przycisk na 3 s
    armed: Option<(String, u64)>,
    seq: u64,
    // `None` przed pierwszym pytaniem; sklep pyta sieć dopiero po wejściu na tę stronę
    store: Option<Result<Vec<zp::store::Item>, String>>,
    asked: Option<std::time::Instant>,
}

thread_local! {
    static ST: Box<RefCell<St>> = Box::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().to_string()
}

fn list() -> Vec<Value> {
    ST.with(|st| {
        let mut st = st.borrow_mut();
        let stale = st.loaded.is_none_or(|t| t.elapsed() > Duration::from_secs(5));
        if stale && !st.loading {
            st.loading = true;
            drop(st);
            run(false, || Ok(zp::user_plugins::list()));
        }
    });
    ST.with(|st| st.borrow().list.clone().unwrap_or_default())
}

// komunikaty z Rusta (np. błędy manifest.json) są dla autora wtyczki, więc idą w całości po przetłumaczonym wstępie
// samo odświeżenie spisu co 5 s nie kasuje błędu ostatniej czynności
fn run<T: serde::Serialize + Send + 'static>(action: bool, job: impl FnOnce() -> Result<Vec<T>, String> + Send + 'static) {
    zp::rt::spawn_blocking(move || {
        let got = job().map(|l| l.into_iter().filter_map(|p| serde_json::to_value(p).ok()).collect::<Vec<_>>());
        let _ = slint::invoke_from_event_loop(move || {
            ST.with(|st| {
                let mut st = st.borrow_mut();
                st.loading = false;
                st.loaded = Some(std::time::Instant::now());
                match got {
                    Ok(l) => {
                        st.list = Some(l);
                        if action {
                            st.error.clear();
                        }
                    }
                    Err(e) => {
                        st.list.get_or_insert_with(Vec::new);
                        st.error = tr("userPluginError").replace("{detail}", &crate::toast::error_text(&e));
                    }
                }
            });
            crate::settings::refresh();
        });
    });
}

fn perms(p: &Value) -> String {
    let list: Vec<String> = p["permissions"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_str)
        .map(|x| {
            let key = format!("userPluginPerm_{x}");
            let name = tr(&key);
            if name == key || name.is_empty() {
                x.to_string()
            } else {
                name
            }
        })
        .collect();
    if list.is_empty() {
        tr("userPluginPermNone")
    } else {
        list.join(", ")
    }
}

fn row(p: &Value, armed: Option<&str>) -> SetRow {
    let id = s(p, "id");
    let author = s(p, "author");
    let mut desc: Vec<String> = Vec::new();
    let about = s(p, "description");
    if !about.is_empty() {
        desc.push(about);
    }
    desc.push(format!("{}: {}", tr("userPluginPerms"), perms(p)));
    let is_armed = armed == Some(id.as_str());
    SetRow {
        id: format!("user-plugin:{id}").into(),
        name: s(p, "name").into(),
        tag: if author.is_empty() { s(p, "version") } else { format!("{} · {author}", s(p, "version")) }.into(),
        desc: desc.join("\n").into(),
        note: s(p, "error").into(),
        tone: 2,
        kind: 12,
        on: p["enabled"].as_bool().unwrap_or(false),
        button: tr(if is_armed { "userPluginRemoveArmed" } else { "userPluginRemove" }).into(),
        // na uzbrojonym przycisku samo „Na pewno?” nie mówi czytnikowi, że znikną też dane wtyczki
        value: format!(
            "{}: {}",
            tr(if is_armed { "userPluginRemoveConfirm" } else { "userPluginRemove" }),
            s(p, "name")
        )
        .into(),
        armed: is_armed,
        ..Default::default()
    }
}

const SET: &str = "user-plugin-set:";

/// Wiersz wtyczki, a pod włączoną jej własne ustawienia.
fn with_settings(p: &Value, armed: Option<&str>) -> Vec<SetRow> {
    let mut out = vec![row(p, armed)];
    let own = p["settings"].as_array().filter(|_| p["enabled"].as_bool() == Some(true));
    out.extend(own.into_iter().flatten().map(|o| {
        let now = &p["chosen"][s(o, "key")];
        SetRow {
            id: format!("{SET}{}:{}", s(p, "id"), s(o, "key")).into(),
            name: s(o, "name").into(),
            sub: 1,
            kind: if now.is_boolean() { 1 } else { 2 },
            on: now.as_bool().unwrap_or(false),
            value: plain(now).into(),
            ..Default::default()
        }
    }));
    out
}

fn plain(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

/// Wtyczka, klucz i możliwe wartości ustawienia z wiersza `id`.
fn setting(id: &str) -> Option<(String, String, Vec<Value>, Value)> {
    let (plugin, key) = id.strip_prefix(SET)?.split_once(':')?;
    let p = list().into_iter().find(|p| p["id"] == plugin)?;
    let o = p["settings"].as_array()?.iter().find(|o| o["key"] == key)?;
    let options = o["options"].as_array().cloned().unwrap_or_default();
    Some((plugin.into(), key.into(), options, p["chosen"][key].clone()))
}

pub fn select_of(id: &str) -> Option<(Vec<(String, String)>, String)> {
    let (_, _, options, now) = setting(id)?;
    Some((options.iter().map(|v| (plain(v), plain(v))).collect(), plain(&now)))
}

pub fn choose(id: &str, value: &str) -> bool {
    let Some((plugin, key, options, _)) = setting(id) else { return false };
    if let Some(v) = options.into_iter().find(|v| plain(v) == value) {
        run(true, move || zp::user_plugins::set_setting(plugin, &key, v));
    }
    true
}

/// Wtyczki ze sklepu, których tu nie ma albo są w starszej wersji.
fn shop(mine: &[Value]) -> Vec<SetRow> {
    ST.with(|st| {
        let mut st = st.borrow_mut();
        if st.asked.is_none_or(|t| t.elapsed() > Duration::from_secs(600)) {
            st.asked = Some(std::time::Instant::now());
            zp::rt::spawn(async {
                let got = zp::store::file().await;
                let _ = slint::invoke_from_event_loop(move || {
                    ST.with(|st| st.borrow_mut().store = Some(got.map(|f| f.map(|f| f.plugins).unwrap_or_default())));
                    crate::settings::refresh();
                });
            });
        }
    });
    let store = ST.with(|st| st.borrow().store.clone());
    let head = |note: String| SetRow {
        id: "plugin-store".into(),
        name: tr("pluginStore").into(),
        desc: tr("pluginStoreDesc").into(),
        note: note.into(),
        tone: 2,
        ..Default::default()
    };
    let items = match store {
        None => return Vec::new(),
        Some(Err(e)) => {
            let mut again = head(tr("pluginStoreFailed").replace("{detail}", &crate::toast::error_text(&e)));
            (again.kind, again.button) = (3, tr("retry").into());
            return vec![again];
        }
        Some(Ok(items)) if items.is_empty() => {
            return vec![SetRow { tone: 0, ..head(tr("pluginStoreNone")) }];
        }
        Some(Ok(items)) => items,
    };
    let fresh: Vec<SetRow> = items
        .iter()
        .filter_map(|i| {
            let p = serde_json::to_value(&i.plugin).ok()?;
            let had = mine.iter().find(|m| m["id"] == p["id"]);
            if had.is_some_and(|m| !zp::user_plugins::newer(&s(&p, "version"), &s(m, "version"))) {
                return None;
            }
            let mut r = row(&p, None);
            r.id = format!("plugin-store:{}", i.plugin.id).into();
            r.kind = 3;
            r.button = tr(if had.is_some() { "pluginStoreUpdate" } else { "pluginStoreInstall" }).into();
            r.value = format!("{}: {}", r.button, r.name).into();
            Some(r)
        })
        .collect();
    let mut out = vec![head(if fresh.is_empty() { tr("pluginStoreEmpty") } else { String::new() })];
    out[0].tone = 0;
    out.extend(fresh);
    out
}

/// Wiersze na stronie Dodatków: nagłówek z dodawaniem i wszystkie, albo same włączone przy filtrze „Włączone”.
pub fn rows(header: Option<SetRow>, only_on: bool) -> Vec<SetRow> {
    let all = list();
    let armed = ST.with(|st| st.borrow().armed.as_ref().map(|a| a.0.clone()));
    let error = ST.with(|st| st.borrow().error.clone());
    let mut out = Vec::new();
    if let Some(mut h) = header.filter(|_| !only_on) {
        h.kind = 3;
        h.button = tr("userPluginInstall").into();
        (h.note, h.tone) = (error.into(), 2);
        out.push(h);
    }
    out.extend(
        all.iter()
            .filter(|p| !only_on || p["enabled"].as_bool() == Some(true))
            .flat_map(|p| with_settings(p, armed.as_deref())),
    );
    if !only_on {
        out.extend(shop(&all));
    }
    out
}

/// Nazwa, autor i opis zawierają każde słowo zapytania.
pub fn find(words: &[String]) -> Vec<SetRow> {
    if words.is_empty() {
        return Vec::new();
    }
    let armed = ST.with(|st| st.borrow().armed.as_ref().map(|a| a.0.clone()));
    list()
        .iter()
        .filter(|p| {
            let text = format!("{} {} {}", s(p, "name"), s(p, "author"), s(p, "description")).to_lowercase();
            words.iter().all(|w| text.contains(&w.to_lowercase()))
        })
        .map(|p| row(p, armed.as_deref()))
        .collect()
}

/// Przycisk w wierszu: „Dodaj z folderu” w nagłówku albo dwuklikowe usuwanie.
pub fn press(id: &str) -> bool {
    if id == "user-plugins" {
        zp::rt::spawn_blocking(|| {
            if let Some(dir) = zp::pick_folder_blocking().filter(|d| !d.trim().is_empty()) {
                let _ = slint::invoke_from_event_loop(move || run(true, move || zp::user_plugins::install(dir)));
            }
        });
        return true;
    }
    if id == "plugin-store" {
        ST.with(|st| {
            let mut st = st.borrow_mut();
            (st.asked, st.store) = (None, None);
        });
        crate::settings::refresh();
        return true;
    }
    if let Some(plugin) = id.strip_prefix("plugin-store:") {
        let plugin = plugin.to_string();
        run(true, move || zp::rt::block_on(zp::store::install(plugin)));
        return true;
    }
    let Some(plugin) = id.strip_prefix("user-plugin:") else {
        return false;
    };
    let plugin = plugin.to_string();
    let armed = ST.with(|st| st.borrow().armed.as_ref().is_some_and(|a| a.0 == plugin));
    if armed {
        ST.with(|st| st.borrow_mut().armed = None);
        run(true, move || zp::user_plugins::remove(plugin));
        return true;
    }
    let token = ST.with(|st| {
        let mut st = st.borrow_mut();
        st.seq += 1;
        st.armed = Some((plugin, st.seq));
        st.seq
    });
    slint::Timer::single_shot(Duration::from_secs(3), move || {
        let reset = ST.with(|st| {
            let mut st = st.borrow_mut();
            let same = st.armed.as_ref().is_some_and(|a| a.1 == token);
            if same {
                st.armed = None;
            }
            same
        });
        if reset {
            crate::settings::refresh();
        }
    });
    true
}

pub fn toggle(id: &str) -> bool {
    if let Some((plugin, key, _, now)) = setting(id) {
        run(true, move || zp::user_plugins::set_setting(plugin, &key, Value::Bool(now != true)));
        return true;
    }
    let Some(plugin) = id.strip_prefix("user-plugin:") else {
        return false;
    };
    // stan zmienia się od razu, więc szybki drugi klik wyłącza, zamiast drugi raz włączać
    let on = ST.with(|st| {
        let mut st = st.borrow_mut();
        let p = st.list.as_mut().and_then(|l| l.iter_mut().find(|p| p["id"].as_str() == Some(plugin)));
        let Some(p) = p else { return false };
        let on = p["enabled"].as_bool() == Some(true);
        p["enabled"] = Value::Bool(!on);
        on
    });
    let plugin = plugin.to_string();
    run(true, move || zp::user_plugins::set_enabled(plugin, !on));
    true
}
