// Okna list: nowa playlista na koncie (NewPlaylistDialog) i folder paska bocznego (FolderDialog).
use crate::form::{self, field, Kind};
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Form, FormField, MenuItem, Nav};
use serde_json::{json, Value};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use zenith_player_lib as zp;

const PRIVACY: [(&str, &str); 3] = [("PRIVATE", "npPrivate"), ("UNLISTED", "npUnlisted"), ("PUBLIC", "npPublic")];

thread_local! {
    // wpisany tytuł i opis przetrwają zamknięcie okna, aż playlista powstanie
    static DRAFT: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static CHOSEN: Cell<usize> = const { Cell::new(0) };
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

pub fn playlist(w: &AppWindow) {
    let text = |i: usize| DRAFT.with(|d| d.borrow().get(i).cloned().unwrap_or_default());
    let fields = vec![
        field("npTitle", text(0), String::new(), false),
        FormField { area: true, ..field("npDesc", text(1), String::new(), false) },
    ];
    form::show(w, Kind::Playlist, &Value::Null, tr("newPlaylist"), fields);
    let f = w.global::<Form>();
    f.set_titled(true);
    f.set_width(480.0);
    f.set_pills_label(tr("npPrivacy").into());
    let pills: Vec<SharedString> = PRIVACY.iter().map(|p| tr(p.1).into()).collect();
    f.set_pills(ModelRc::new(VecModel::from(pills)));
    f.set_pill(CHOSEN.get() as i32);
    f.set_left(tr("npCancel").into());
    f.set_ok(tr("npCreate").into());
    f.set_busy_text(tr("npCreating").into());
    f.set_ok_off(text(0).trim().is_empty());
    f.set_open(true);
}

pub fn choose(w: &AppWindow, i: i32) {
    CHOSEN.set((i.max(0) as usize).min(PRIVACY.len() - 1));
    w.global::<Form>().set_pill(i);
}

/// Tekst pola się zmienił albo okno się zamyka.
pub fn keep(w: &AppWindow) {
    let v = form::values();
    w.global::<Form>().set_ok_off(v.first().is_none_or(|t| t.trim().is_empty()));
    DRAFT.with(|d| *d.borrow_mut() = v);
}

pub fn create(w: &AppWindow) {
    let mut v = form::values().into_iter();
    let (title, desc) = (v.next().unwrap_or_default(), v.next().unwrap_or_default());
    let privacy = PRIVACY[CHOSEN.get()].0;
    let f = w.global::<Form>();
    f.set_busy(true);
    f.set_failed(SharedString::new());
    let task = zp::rt::spawn(async move { crate::playlists::new_list(&title, &desc, privacy).await });
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        let Some(w) = weak.upgrade() else { return };
        let f = w.global::<Form>();
        f.set_busy(false);
        match got {
            Ok(Some(_)) => {
                form::close(&w);
                DRAFT.with(|d| d.borrow_mut().clear());
                CHOSEN.set(0);
                crate::sidebar::load_user();
                w.global::<Nav>().invoke_go("library:playlists".into());
            }
            Err(e) if e.contains("session expired") => {
                form::close(&w);
                toast::push(&tr("sessionExpired"), Tone::Error);
                crate::library::session_expired();
            }
            other => {
                zp::diag::warn(format!("[native] nowa playlista: {other:?}"));
                f.set_failed(tr("npError").into());
            }
        }
    });
}

// ---------- foldery ----------

const NEW: &str = "__new";
const FOLDER_NAME: usize = 80;

#[derive(Clone, Default)]
struct FolderEdit {
    // przenoszona lista; pusta przy zmianie nazwy folderu `target`
    list: String,
    // folder, „” bez folderu albo NEW
    target: String,
}

thread_local! {
    static FOLDER: RefCell<FolderEdit> = RefCell::default();
}

fn folder_form(w: &AppWindow, edit: FolderEdit, title: &str, fields: Vec<FormField>) {
    form::show(w, Kind::Folder, &Value::Null, tr(title), fields);
    FOLDER.with(|f| *f.borrow_mut() = edit);
    let f = w.global::<Form>();
    f.set_titled(true);
    f.set_width(480.0);
    f.set_note(tr("folderLocalHint").into());
    f.set_left(tr("npCancel").into());
    f.set_ok(tr("saveChanges").into());
    folder_check(w);
    f.set_open(true);
}

/// „Przenieś do folderu” listy z paska, menedżera albo Biblioteki.
pub fn folder_move(w: &AppWindow, list: &str) {
    let target = crate::library::shelf()["assign"][list].as_str().unwrap_or("").to_string();
    let edit = FolderEdit { list: list.into(), target: target.clone() };
    folder_form(w, edit, "moveToFolder", vec![folder_select(&target)]);
}

pub fn folder_rename(w: &AppWindow, id: &str, name: String) {
    let edit = FolderEdit { target: id.into(), ..FolderEdit::default() };
    folder_form(w, edit, "renameFolder", vec![field("folderName", name, String::new(), false)]);
}

/// Pozycje listy wyboru: bez folderu, foldery paska i nowy folder.
fn folders() -> Vec<(String, String)> {
    let sh = crate::library::shelf();
    let text = |f: &Value, k: &str| f[k].as_str().unwrap_or("").to_string();
    std::iter::once((String::new(), tr("noFolder")))
        .chain(sh["folders"].as_array().into_iter().flatten().map(|f| (text(f, "id"), text(f, "name"))))
        .chain(std::iter::once((NEW.into(), tr("newFolder"))))
        .collect()
}

fn folder_select(target: &str) -> FormField {
    let label = folders().into_iter().find(|f| f.0 == target).map_or_else(|| tr("noFolder"), |f| f.1);
    FormField { select: true, ..field("folder", label, String::new(), false) }
}

pub fn folder_options(w: &AppWindow, anchor: [f32; 4]) {
    let now = FOLDER.with(|f| f.borrow().target.clone());
    let items = folders()
        .into_iter()
        .map(|(id, name)| MenuItem {
            mark: id == now,
            // pusty klucz menu bierze za napis bez akcji
            key: format!("to:{id}").into(),
            section: SharedString::new(),
            label: name.into(),
            hint: SharedString::new(),
            danger: false,
        })
        .collect();
    crate::menu::open(w, "form", anchor, items, |w, key| {
        let to = key.strip_prefix("to:").unwrap_or("").to_string();
        let mut fields = vec![folder_select(&to)];
        if to == NEW {
            fields.push(field("folderName", String::new(), String::new(), false));
        }
        FOLDER.with(|f| f.borrow_mut().target = to);
        form::set_fields(w, fields);
        folder_check(w);
    });
}

/// „Zapisz” czeka na nazwę, gdy okno o nią pyta.
pub fn folder_check(w: &AppWindow) {
    let e = FOLDER.with(|f| f.borrow().clone());
    let named = e.list.is_empty() || e.target == NEW;
    let empty = form::values().last().is_none_or(|n| n.trim().is_empty());
    w.global::<Form>().set_ok_off(named && empty);
}

pub fn folder_save(w: &AppWindow) {
    let e = FOLDER.with(|f| f.borrow().clone());
    let name = form::values().pop().unwrap_or_default();
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    let next = foldered(crate::library::shelf(), &e, &name, &format!("f{ms:x}"));
    crate::library::shelf_save(&next);
    form::close(w);
    crate::library::shelf_changed();
}

/// Pasek po zmianie: nowa nazwa folderu albo lista w folderze `target` (nowy dostaje `id`).
fn foldered(mut sh: Value, e: &FolderEdit, name: &str, id: &str) -> Value {
    let name: String = name.trim().chars().take(FOLDER_NAME).collect();
    if e.list.is_empty() {
        for f in sh["folders"].as_array_mut().into_iter().flatten().filter(|f| f["id"] == e.target.as_str()) {
            f["name"] = json!(name);
        }
        return sh;
    }
    let to = if e.target == NEW { id } else { &e.target };
    if e.target == NEW {
        if let Some(fs) = sh["folders"].as_array_mut() {
            fs.push(json!({ "id": id, "name": name }));
        }
    }
    let known = sh["folders"].as_array().is_some_and(|f| f.iter().any(|x| x["id"] == to));
    if let Some(a) = sh["assign"].as_object_mut() {
        if known {
            a.insert(e.list.clone(), json!(to));
        } else {
            a.remove(&e.list);
        }
    }
    sh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_moves_between_folders_and_a_folder_changes_its_name() {
        let sh = json!({ "folders": [{ "id": "a", "name": "A" }], "assign": {} });
        let to = |target: &str| FolderEdit { list: "lib:1".into(), target: target.into() };
        let moved = foldered(sh.clone(), &to("a"), "", "x");
        assert_eq!(moved["assign"]["lib:1"], "a");
        assert_eq!(foldered(moved.clone(), &to(""), "", "x"), sh);
        assert_eq!(foldered(moved, &to("gone"), "", "x"), sh);
        let made = foldered(sh.clone(), &to(NEW), "  Nowy ", "x");
        assert_eq!((&made["folders"][1]["name"], &made["assign"]["lib:1"]), (&json!("Nowy"), &json!("x")));
        let edit = FolderEdit { target: "a".into(), ..FolderEdit::default() };
        assert_eq!(foldered(sh, &edit, "B", "x")["folders"][0]["name"], "B");
    }
}
