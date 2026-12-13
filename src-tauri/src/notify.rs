//! Powiadomienia systemowe: nowy utwór, gdy okna nie widać, premiery i rozpoznany utwór. Na macOS ich nie ma.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Manager};

// szybkie przeskakiwanie utworów ma dać jedno powiadomienie, o tym ostatnim
const SETTLE: Duration = Duration::from_millis(700);
const COVER_PX: u32 = 240;

static LAST: Mutex<String> = Mutex::new(String::new());
static TURN: AtomicU64 = AtomicU64::new(0);

/// Tylko zmiana na inny utwór: ta sama piosenka po pauzie albo z doczytaną okładką nie powiadamia drugi raz.
fn is_new(last: &mut String, title: &str, artist: &str) -> bool {
    let song = format!("{title}\n{artist}");
    if title.is_empty() || *last == song {
        return false;
    }
    let first = last.is_empty();
    *last = song;
    !first
}

fn hidden(app: &AppHandle) -> bool {
    app.get_webview_window("main")
        .is_none_or(|w| !w.is_visible().unwrap_or(true) || w.is_minimized().unwrap_or(false))
}

pub fn song(app: &AppHandle, id: &str, title: &str, artist: &str, art: &str, playing: bool) {
    let last = &mut *LAST.lock().unwrap_or_else(|p| p.into_inner());
    if !playing || !is_new(last, title, artist) {
        return;
    }
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    let (app, title, artist, art) = (
        app.clone(),
        title.to_string(),
        artist.to_string(),
        match crate::local_files::is_local_id(id) {
            true => format!("{}{id}", crate::cover_cache::LOCAL),
            false => art.to_string(),
        },
    );
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SETTLE).await;
        if TURN.load(Ordering::SeqCst) != turn
            || !crate::prefs::plugin_on("track-notify")
            || !hidden(&app)
        {
            return;
        }
        let cover = match art.is_empty() {
            true => None,
            false => crate::cover_cache::get(COVER_PX, art).await.ok(),
        };
        let note = Note {
            title,
            body: artist,
            cover,
            release: None,
        };
        let shown = tauri::async_runtime::spawn_blocking(move || imp::show(&app, note));
        if let Ok(Err(e)) = shown.await {
            crate::diag::warn(format!("[zenith] song notification failed: {e}"));
        }
    });
}

/// Wynik rozpoznawania, gdy Zenitha nie ma na wierzchu; kliknięcie pokazuje okno z wynikami szukania.
pub fn recognized(app: &AppHandle, title: String, body: String) {
    let note = Note {
        title,
        body,
        cover: None,
        release: None,
    };
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = imp::show(&app, note) {
            crate::diag::warn(format!("[zenith] notification failed: {e}"));
        }
    });
}

struct Note {
    title: String,
    body: String,
    cover: Option<Vec<u8>>,
    /// Premiera: album do otwarcia po kliknięciu, a pusty tekst to strona nowości.
    release: Option<String>,
}

pub async fn release(
    app: &AppHandle,
    title: String,
    body: String,
    art: &serde_json::Value,
    open: String,
) -> Result<(), String> {
    let art = art.as_str().unwrap_or_default().to_string();
    let note = Note {
        title,
        body,
        cover: crate::cover_cache::get(COVER_PX, art).await.ok(),
        release: Some(open),
    };
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || imp::show(&app, note))
        .await
        .map_err(|e| e.to_string())?
}

fn clicked(app: &AppHandle, release: Option<String>) {
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        crate::show_main_window(&a);
        if let Some(id) = release {
            crate::deeplink::send(&a, "zenith-release", &id);
        }
    });
}

/// Wyłączone w systemie: przełącznik w ustawieniach sam z siebie nic by nie dał.
#[tauri::command(async)]
pub fn song_notify_blocked(app: AppHandle) -> bool {
    imp::blocked(&app)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use windows::core::{Interface, HSTRING};
    use windows::Data::Xml::Dom::{XmlDocument, XmlElement};
    use windows::Foundation::{DateTime, IReference, PropertyValue, TypedEventHandler};
    use windows::UI::Notifications::{
        NotificationSetting, ToastNotification, ToastNotificationManager, ToastNotifier,
    };

    const EPOCH_TICKS: i64 = 116_444_736_000_000_000;

    /// Wersja portable nie ma skrótu w menu Start, a bez niego albo tego wpisu Windows odrzuca powiadomienia.
    fn register(app: &AppHandle, id: &str) -> Result<(), String> {
        let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
        let icon = dir.join("notify-icon.png");
        std::fs::write(&icon, include_bytes!("../icons/128x128.png")).map_err(|e| e.to_string())?;
        let key = format!(r"Software\Classes\AppUserModelId\{id}");
        crate::deeplink::set_user_value(&key, "DisplayName", "Zenith")?;
        crate::deeplink::set_user_value(&key, "IconUri", &icon.to_string_lossy())
    }

    /// None, gdy powiadomienia są wyłączone w ustawieniach Windows.
    fn notifier(app: &AppHandle) -> Result<Option<ToastNotifier>, String> {
        static REGISTERED: AtomicBool = AtomicBool::new(false);
        let id = &app.config().identifier;
        let get = || -> windows::core::Result<Option<ToastNotifier>> {
            let n = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(id))?;
            Ok((n.Setting()? == NotificationSetting::Enabled).then_some(n))
        };
        match get() {
            Ok(Some(n)) => Ok(Some(n)),
            _ => {
                if !REGISTERED.swap(true, Ordering::SeqCst) {
                    register(app, id)?;
                }
                get().map_err(|e| e.to_string())
            }
        }
    }

    pub fn blocked(app: &AppHandle) -> bool {
        matches!(notifier(app), Ok(None))
    }

    pub(super) fn xml(
        title: &str,
        artist: &str,
        cover: Option<&str>,
    ) -> windows::core::Result<XmlDocument> {
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(
            "<toast><visual><binding template=\"ToastGeneric\"/></visual><audio silent=\"true\"/></toast>",
        ))?;
        let binding: XmlElement = doc
            .GetElementsByTagName(&HSTRING::from("binding"))?
            .Item(0)?
            .cast()?;
        // węzły zamiast sklejania tekstu: tytuł z „&” albo „<” nie psuje dokumentu
        for text in [title, artist] {
            let el = doc.CreateElement(&HSTRING::from("text"))?;
            el.SetInnerText(&HSTRING::from(text))?;
            binding.AppendChild(&el)?;
        }
        if let Some(src) = cover {
            let img = doc.CreateElement(&HSTRING::from("image"))?;
            img.SetAttribute(
                &HSTRING::from("placement"),
                &HSTRING::from("appLogoOverride"),
            )?;
            img.SetAttribute(&HSTRING::from("src"), &HSTRING::from(src))?;
            binding.AppendChild(&img)?;
        }
        Ok(doc)
    }

    pub fn show(app: &AppHandle, note: Note) -> Result<(), String> {
        let Some(notifier) = notifier(app)? else {
            return Ok(());
        };
        // jeden znacznik: nowy utwór zastępuje poprzedni w Centrum powiadomień, zamiast się do niego dokładać
        let (tag, keep) = match note.release {
            None => ("song", Duration::from_secs(300)),
            Some(_) => ("release", Duration::from_secs(3 * 86_400)),
        };
        // Windows czyta plik dopiero przy rysowaniu, więc kolejny utwór nie może nadpisać tego samego
        let file = match note.release {
            None => format!("notify-{}.jpg", TURN.load(Ordering::SeqCst) % 2),
            Some(_) => "notify-release.jpg".into(),
        };
        let file = app
            .path()
            .app_cache_dir()
            .map_err(|e| e.to_string())?
            .join(file);
        let src = note
            .cover
            .filter(|bytes| std::fs::write(&file, bytes).is_ok())
            .and_then(|_| url::Url::from_file_path(&file).ok());
        let app = app.clone();
        let send = || -> windows::core::Result<()> {
            let toast = ToastNotification::CreateToastNotification(&xml(
                &note.title,
                &note.body,
                src.as_ref().map(|u| u.as_str()),
            )?)?;
            toast.SetTag(&HSTRING::from(tag))?;
            let now = std::time::SystemTime::now() + keep;
            let since = now.duration_since(std::time::UNIX_EPOCH).unwrap_or(keep);
            let at = DateTime {
                UniversalTime: EPOCH_TICKS + (since.as_nanos() / 100) as i64,
            };
            let at: IReference<DateTime> = PropertyValue::CreateDateTime(at)?.cast()?;
            toast.SetExpirationTime(&at)?;
            toast.Activated(&TypedEventHandler::new(move |_, _| {
                clicked(&app, note.release.clone());
                Ok(())
            }))?;
            notifier.Show(&toast)
        };
        send().map_err(|e| e.to_string())
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::AtomicU32;
    use std::sync::OnceLock;
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::Value;

    const NAME: &str = "org.freedesktop.Notifications";
    const TIMEOUT_MS: i32 = 5000;

    /// Nazwa ikony i pliku .desktop; we Flatpaku obie to identyfikator aplikacji.
    fn app_name(plain: &str) -> String {
        std::env::var("FLATPAK_ID").unwrap_or_else(|_| plain.into())
    }

    static SHOWN: AtomicU32 = AtomicU32::new(0);
    static RELEASE: Mutex<(u32, String)> = Mutex::new((0, String::new()));
    static CONN: OnceLock<Connection> = OnceLock::new();

    fn proxy() -> zbus::Result<Proxy<'static>> {
        let conn = match CONN.get() {
            Some(c) => c,
            None => {
                let c = Connection::session()?;
                CONN.get_or_init(|| c)
            }
        };
        Proxy::new(conn, NAME, "/org/freedesktop/Notifications", NAME)
    }

    // kliknięcie przychodzi sygnałem, osobno od samego powiadomienia
    fn watch_clicks(app: &AppHandle) {
        static ONCE: std::sync::Once = std::sync::Once::new();
        let app = app.clone();
        ONCE.call_once(|| {
            std::thread::spawn(move || -> zbus::Result<()> {
                for msg in proxy()?.receive_signal("ActionInvoked")? {
                    let (id, _) = msg.body().deserialize::<(u32, String)>()?;
                    let release = RELEASE.lock().unwrap_or_else(|p| p.into_inner()).clone();
                    if id == release.0 {
                        clicked(&app, Some(release.1));
                    } else if id == SHOWN.load(Ordering::SeqCst) {
                        clicked(&app, None);
                    }
                }
                Ok(())
            });
        });
    }

    /// Obraz w samym wywołaniu, bo ścieżki z piaskownicy Flatpaka serwer powiadomień nie odczyta.
    fn image_data(jpeg: &[u8]) -> Option<Value<'static>> {
        let img = image::load_from_memory(jpeg).ok()?.to_rgb8();
        let (w, h) = (img.width() as i32, img.height() as i32);
        Some(Value::from((
            w,
            h,
            w * 3,
            false,
            8i32,
            3i32,
            img.into_raw(),
        )))
    }

    pub fn blocked(_: &AppHandle) -> bool {
        false
    }

    pub fn show(app: &AppHandle, note: Note) -> Result<(), String> {
        watch_clicks(app);
        let song = note.release.is_none();
        let mut hints: HashMap<&str, Value> = HashMap::from([
            // utwór po chwili jest nieaktualny, a premiera ma zostać na liście powiadomień
            ("transient", Value::from(song)),
            ("suppress-sound", Value::from(true)),
            ("desktop-entry", Value::from(app_name("Zenith"))),
        ]);
        if let Some(img) = note.cover.as_deref().and_then(image_data) {
            hints.insert("image-data", img);
        }
        // treść przyjmuje znaczniki HTML, tytuł nie
        let body = note.body.replace('&', "&amp;").replace('<', "&lt;");
        let id: u32 = proxy()
            .and_then(|p| {
                p.call(
                    "Notify",
                    &(
                        "Zenith",
                        if song {
                            SHOWN.load(Ordering::SeqCst)
                        } else {
                            0
                        },
                        app_name("zenith-player"),
                        note.title.as_str(),
                        body,
                        ["default", ""].as_slice(),
                        hints,
                        TIMEOUT_MS,
                    ),
                )
            })
            .map_err(|e| e.to_string())?;
        match note.release {
            None => SHOWN.store(id, Ordering::SeqCst),
            Some(open) => *RELEASE.lock().unwrap_or_else(|p| p.into_inner()) = (id, open),
        }
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub fn blocked(_: &tauri::AppHandle) -> bool {
        false
    }

    pub fn show(_: &tauri::AppHandle, _: super::Note) -> Result<(), String> {
        Err("unsupported".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_notification_per_song_and_none_for_the_one_already_playing() {
        let mut last = String::new();
        assert!(!is_new(&mut last, "First", "Band"));
        assert!(!is_new(&mut last, "First", "Band"));
        assert!(is_new(&mut last, "Second", "Band"));
        assert!(!is_new(&mut last, "", ""));
        assert!(!is_new(&mut last, "Second", "Band"));
        assert!(is_new(&mut last, "First", "Band"));
    }

    #[cfg(windows)]
    #[test]
    fn titles_with_markup_stay_text() {
        let doc = imp::xml("Rock & <Roll>", "A \"B\"", Some("file:///C:/a%20b.jpg")).unwrap();
        let out = doc.GetXml().unwrap().to_string();
        assert!(
            out.contains("<text>Rock &amp; &lt;Roll&gt;</text>"),
            "{out}"
        );
        assert!(out.contains("placement=\"appLogoOverride\""), "{out}");
        assert!(out.contains("src=\"file:///C:/a%20b.jpg\""), "{out}");
    }
}
