// LinuxNotes.tsx: droga ręczna tam, gdzie pulpit Linuksa nie pozwala aplikacji zrobić tego samej.
use crate::ui::SetRow;
use std::cell::RefCell;
use zenith_player_lib as zp;

const GUIDE: &str =
    "https://github.com/tonieninja/zenith-player/blob/main/docs/TROUBLESHOOTING.md#linux";
const HYPRLAND: &str = r#"# hyprland.conf (0.53+)
windowrule = match:title ^Zenith (Mini|Lyrics).*, float on, pin on

-- hyprland.lua (0.55+)
hl.window_rule({ match = { title = "^Zenith (Mini|Lyrics).*" }, float = true, pin = true })"#;
const SWAY: &str = r#"for_window [title="^Zenith (Mini|Lyrics)"] floating enable, sticky enable"#;

thread_local! {
    static LIMITS: RefCell<Option<zp::LinuxLimits>> = const { RefCell::new(None) };
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn rules(desktop: &str) -> Option<&'static str> {
    match desktop {
        "hyprland" => Some(HYPRLAND),
        "sway" => Some(SWAY),
        _ => None,
    }
}

fn row(id: &str, desc: String) -> SetRow {
    SetRow {
        id: format!("linux:{id}").into(),
        desc: desc.into(),
        sub: 1,
        ..SetRow::default()
    }
}

fn note(entry: &str, l: &zp::LinuxLimits) -> Vec<SetRow> {
    match entry {
        "mini-player" | "lyrics-overlay" => {
            let Some(desktop) = l.no_pin.as_deref() else {
                return Vec::new();
            };
            let how = match rules(desktop) {
                Some(_) => "waylandPinRules",
                None if desktop.contains("gnome") => "waylandPinGnome",
                None => "waylandPinOther",
            };
            let mut out = vec![row("pin", format!("{} {}", tr("waylandPin"), tr(how)))];
            if let Some(r) = rules(desktop) {
                out.push(SetRow {
                    kind: 16,
                    value: r.into(),
                    ..row("rules", String::new())
                });
            }
            out
        }
        "global-hotkeys" if l.no_hotkeys => vec![row("hotkeys", tr("hkNoPortal"))],
        "dualsense-pad" if l.no_pad => vec![SetRow {
            kind: 3,
            button: tr("linuxGuide").into(),
            ..row("guide", tr("dualSenseNoAccess"))
        }],
        _ => Vec::new(),
    }
}

/// Granice pulpitu pyta inny wątek (pęk kluczy to D-Bus), a panel dostaje je chwilę później.
fn limits<T>(f: impl FnOnce(&zp::LinuxLimits) -> T) -> Option<T> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    LIMITS.with(|l| {
        let l = l.borrow();
        if l.is_none() {
            zp::rt::spawn_blocking(|| {
                let got = zp::linux_limits_now();
                let _ = slint::invoke_from_event_loop(move || {
                    LIMITS.with(|l| *l.borrow_mut() = Some(got));
                    crate::settings::refresh();
                });
            });
        }
        l.as_ref().map(f)
    })
}

/// Ustawienia otwarte od nowa pytają jeszcze raz, bo pad i portal skrótów pojawiają się w trakcie pracy.
pub fn forget() {
    LIMITS.with(|l| l.borrow_mut().take());
}

/// Podpowiedzi na górę panelu wpisu; poza Linuksem zawsze puste.
pub fn rows(entry: &str) -> Vec<SetRow> {
    limits(|l| note(entry, l)).unwrap_or_default()
}

/// keyringNone pod „Zapamiętaj logowanie”.
pub fn no_keyring() -> bool {
    limits(|l| l.no_keyring).unwrap_or(false)
}

pub fn press(id: &str) -> bool {
    let guide = id == "linux:guide";
    if guide {
        crate::settings::open_url(GUIDE);
    }
    guide
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_desktop_gets_its_own_way() {
        let on = |desktop: Option<&str>| zp::LinuxLimits {
            no_pin: desktop.map(str::to_string),
            no_hotkeys: false,
            no_pad: true,
            no_keyring: false,
        };
        assert!(note("mini-player", &on(None)).is_empty());
        let sway = note("mini-player", &on(Some("sway")));
        assert_eq!(sway.len(), 2);
        assert!(sway[1].value.contains("for_window"));
        let gnome = note("lyrics-overlay", &on(Some("ubuntu:gnome")));
        assert_eq!(gnome.len(), 1);
        assert!(gnome[0].desc.contains(&tr("waylandPinGnome")));
        assert!(note("global-hotkeys", &on(None)).is_empty());
        assert_eq!(note("dualsense-pad", &on(None)).len(), 1);
    }
}
