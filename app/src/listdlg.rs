// NewPlaylistDialog: nowa playlista na koncie YouTube Music.
use crate::form::{self, field, Kind};
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Form, FormField, Nav};
use serde_json::Value;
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
