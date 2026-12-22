// Własne wtyczki w Ustawieniach → Dodatki (UserPlugins.tsx); kod działa w piaskownicy js_box po stronie silnika.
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
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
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
// samo odświeżenie spisu co 5 s nie kasuje błędu ostatniej czynności (jak w oknie WebView)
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
            .map(|p| row(p, armed.as_deref())),
    );
    out
}

/// find z useUserPlugins: nazwa, autor i opis zawierają każde słowo zapytania.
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
