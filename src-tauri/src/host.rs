// Katalogi aplikacji, zdarzenia do okien i wątek UI instaluje ten, kto rysuje.
use serde::Serialize;
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq)]
pub struct Dirs {
    pub data: PathBuf,
    pub local_data: PathBuf,
    pub cache: PathBuf,
    pub config: PathBuf,
    pub log: PathBuf,
}

impl Dirs {
    pub fn for_id(id: &str) -> Option<Self> {
        match crate::portable::root(id) {
            Some(dir) => Some(Self::inside(dir)),
            None => Self::profile(id),
        }
    }

    /// Wszystko w jednym folderze; nazwy z `data` i `local_data` się nie pokrywają, bo na macOS to też jedno miejsce.
    fn inside(dir: &std::path::Path) -> Self {
        Self {
            data: dir.into(),
            local_data: dir.into(),
            cache: dir.into(),
            config: dir.into(),
            log: dir.join("logs"),
        }
    }

    /// Te same katalogi co w 4.x (`app.path()` z Tauri 2), żeby 5.0 czytało dotychczasowe dane.
    pub(crate) fn profile(id: &str) -> Option<Self> {
        let log = if cfg!(target_os = "macos") {
            ::dirs::home_dir()?.join("Library/Logs").join(id)
        } else {
            ::dirs::data_local_dir()?.join(id).join("logs")
        };
        Some(Self {
            data: ::dirs::data_dir()?.join(id),
            local_data: ::dirs::data_local_dir()?.join(id),
            cache: ::dirs::cache_dir()?.join(id),
            config: ::dirs::config_dir()?.join(id),
            log,
        })
    }
}

pub trait Ui: Send + Sync {
    /// `to`: etykieta okna (np. "main", "mini") albo None, gdy zdarzenie idzie do wszystkich.
    fn emit(&self, to: Option<&str>, event: &str, payload: serde_json::Value);
    /// Zwraca false, gdy pętla UI już nie działa.
    fn on_main(&self, f: Box<dyn FnOnce() + Send>) -> bool;
    /// Polecenie dla okna głównego, które nie może przepaść, gdy okno jeszcze wstaje; `wake` budzi uśpione.
    fn deliver(&self, event: &'static str, payload: &str, wake: bool);
    fn show_main(&self);
    /// Widoczne = nie schowane do zasobnika i nie zminimalizowane.
    fn main_visible(&self) -> bool;
    fn main_focused(&self) -> bool;
    /// Ostatni pilot się rozłączył; okno może zwolnić to, co trzymało dla niego.
    fn remote_idle(&self) {}
}

static ID: OnceLock<String> = OnceLock::new();
static DIRS: OnceLock<Dirs> = OnceLock::new();
static UI: OnceLock<Box<dyn Ui>> = OnceLock::new();

pub fn install(id: &str, ui: Box<dyn Ui>) {
    let _ = ID.set(id.to_string());
    if let Some(d) = Dirs::for_id(id) {
        let _ = DIRS.set(d);
    }
    let _ = UI.set(ui);
}

/// Identyfikator aplikacji (com.zenithplayer.desktop), pusty przed `install`.
pub fn id() -> &'static str {
    ID.get().map_or("", String::as_str)
}

/// None przed startem okna i w testach; wołający traktuje to jak brak katalogu.
pub fn dirs() -> Option<&'static Dirs> {
    DIRS.get()
}

/// Katalogi nie są jeszcze znane: przed startem okna albo w teście.
#[derive(Debug)]
pub struct NoDirs;

impl std::fmt::Display for NoDirs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("app directories are not known yet")
    }
}

impl std::error::Error for NoDirs {}

fn dir(pick: fn(&Dirs) -> &PathBuf) -> Result<PathBuf, NoDirs> {
    DIRS.get().map(|d| pick(d).clone()).ok_or(NoDirs)
}

pub fn data_dir() -> Result<PathBuf, NoDirs> {
    dir(|d| &d.data)
}

pub fn local_data_dir() -> Result<PathBuf, NoDirs> {
    dir(|d| &d.local_data)
}

pub fn cache_dir() -> Result<PathBuf, NoDirs> {
    dir(|d| &d.cache)
}

pub fn config_dir() -> Result<PathBuf, NoDirs> {
    dir(|d| &d.config)
}

pub fn log_dir() -> Result<PathBuf, NoDirs> {
    dir(|d| &d.log)
}

pub fn emit(event: &str, payload: impl Serialize) {
    send(None, event, payload);
}

pub fn emit_to(window: &str, event: &str, payload: impl Serialize) {
    send(Some(window), event, payload);
}

fn send(to: Option<&str>, event: &str, payload: impl Serialize) {
    let Some(ui) = UI.get() else { return };
    match serde_json::to_value(payload) {
        Ok(v) => ui.emit(to, event, v),
        Err(e) => crate::diag::debug(format!("[host] {event}: {e}")),
    }
}

pub fn on_main(f: impl FnOnce() + Send + 'static) -> bool {
    UI.get().is_some_and(|ui| ui.on_main(Box::new(f)))
}

pub fn deliver(event: &'static str, payload: &str, wake: bool) {
    if let Some(ui) = UI.get() {
        ui.deliver(event, payload, wake);
    }
}

pub fn show_main() {
    if let Some(ui) = UI.get() {
        ui.show_main();
    }
}

pub fn main_visible() -> bool {
    UI.get().is_some_and(|ui| ui.main_visible())
}

pub fn main_focused() -> bool {
    UI.get().is_some_and(|ui| ui.main_focused())
}

pub fn remote_idle() {
    if let Some(ui) = UI.get() {
        ui.remote_idle();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirs_match_tauri_layout() {
        let d = Dirs::for_id("com.zenithplayer.desktop").unwrap();
        assert!(d.data.ends_with("com.zenithplayer.desktop"));
        assert_eq!(
            d.data,
            ::dirs::data_dir().unwrap().join("com.zenithplayer.desktop")
        );
        assert_eq!(
            d.local_data,
            ::dirs::data_local_dir()
                .unwrap()
                .join("com.zenithplayer.desktop")
        );
        assert_eq!(
            d.cache,
            ::dirs::cache_dir()
                .unwrap()
                .join("com.zenithplayer.desktop")
        );
        if cfg!(windows) {
            assert_eq!(d.log, d.local_data.join("logs"));
        }
    }

    #[test]
    fn events_before_install_are_dropped_quietly() {
        emit("nobody-listens", 1);
        assert!(!on_main(|| {}) || UI.get().is_some());
    }
}
