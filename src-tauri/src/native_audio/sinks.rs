// Wyjścia serwera dźwięku na Linuksie: ALSA zna tylko „default” i surowe karty, bez słuchawek Bluetooth.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]
use std::ffi::OsString;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Identyfikator i nazwa dla użytkownika.
pub type Outputs = Vec<(String, String)>;

pub const PREFIX: &str = "sink:";
// wtyczki ALSA PipeWire i Pulse czytają docelowe wyjście tylko stąd, w chwili otwierania strumienia
const VARS: [&str; 2] = ["PIPEWIRE_NODE", "PULSE_SINK"];

fn parse(out: &str) -> Outputs {
    let mut list = Outputs::new();
    for line in out.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix("Name: ") {
            list.push((format!("{PREFIX}{name}"), name.to_string()));
        } else if let Some(desc) = line.strip_prefix("Description: ") {
            if let Some(last) = list.last_mut() {
                last.1 = desc.to_string();
            }
        }
    }
    list
}

fn pactl(args: &[&str]) -> Option<String> {
    let mut cmd = std::process::Command::new("pactl");
    let o = cmd.args(args).env("LC_ALL", "C").output().ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Pusto bez `pactl` albo serwera dźwięku.
pub fn list() -> Outputs {
    pactl(&["list", "sinks"]).map_or_else(Outputs::new, |o| parse(&o))
}

/// Karta ALSA stojąca za wyjściem serwera; słuchawki Bluetooth i wyjścia sieciowe jej nie mają.
fn card(sinks: &str, name: &str) -> Option<String> {
    let sink = sinks.split("Sink #").find(|s| {
        s.lines()
            .any(|l| l.trim().strip_prefix("Name: ") == Some(name))
    })?;
    let prop = |key: &str| {
        sink.lines()
            .find_map(|l| l.trim().strip_prefix(key)?.strip_prefix(" = \""))?
            .strip_suffix('"')
    };
    Some(format!(
        "hw:{},{}",
        prop("alsa.card")?,
        prop("alsa.device")?
    ))
}

/// Adres `hw:` wyjścia z listy i nazwa u serwera dźwięku, który musi najpierw oddać tę kartę.
#[cfg(target_os = "linux")]
pub fn hw(id: &str) -> Option<(String, Option<String>)> {
    let direct = id.strip_prefix("plug").unwrap_or(id);
    if direct.starts_with("hw:") {
        return Some((direct.into(), None));
    }
    let name = match id.strip_prefix(PREFIX) {
        Some(n) => n.to_string(),
        // „default” to wyjście wybrane w systemie
        None => pactl(&["info"])?
            .lines()
            .find_map(|l| l.strip_prefix("Default Sink: "))?
            .to_string(),
    };
    Some((card(&pactl(&["list", "sinks"])?, &name)?, Some(name)))
}

/// Wyjście uśpione u serwera dźwięku na czas grania prosto do karty.
#[cfg(target_os = "linux")]
pub struct Held(String);

#[cfg(target_os = "linux")]
impl Held {
    pub fn take(name: String) -> Held {
        pactl(&["suspend-sink", &name, "1"]);
        Held(name)
    }
}

#[cfg(target_os = "linux")]
impl Drop for Held {
    fn drop(&mut self) {
        pactl(&["suspend-sink", &self.0, "0"]);
    }
}

// wątek wyjścia pyta o wybrane słuchawki nawet co 500 ms, a każde pytanie to nowy proces
pub fn present(id: &str) -> bool {
    static SEEN: Mutex<Option<(Instant, Outputs)>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|p| p.into_inner());
    if !seen
        .as_ref()
        .is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(1))
    {
        *seen = Some((Instant::now(), list()));
    }
    seen.as_ref()
        .is_some_and(|(_, l)| l.iter().any(|(i, _)| i == id))
}

/// Kieruje otwierany strumień na wyjście; po otwarciu zmienne znikają, bo odziedziczyłaby je przeglądarka z linku.
pub struct Route([Option<OsString>; 2]);

impl Route {
    pub fn to(id: &str) -> Option<Route> {
        let sink = id.strip_prefix(PREFIX)?;
        let old = VARS.map(std::env::var_os);
        for v in VARS {
            std::env::set_var(v, sink);
        }
        Some(Route(old))
    }
}

impl Drop for Route {
    fn drop(&mut self) {
        for (v, old) in VARS.iter().zip(&mut self.0) {
            match old.take() {
                Some(o) => std::env::set_var(v, o),
                None => std::env::remove_var(v),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pactl_output_becomes_names_people_know() {
        let out = "Sink #47\n\tState: RUNNING\n\tName: alsa_output.pci-0000_00_1f.3.analog-stereo\n\tDescription: Built-in Audio Analog Stereo\n\tDriver: PipeWire\n\tProperties:\n\t\tdevice.description = \"Name: x\"\n\nSink #90\n\tName: bluez_output.AC_80_0A.1\n\tDescription: WH-1000XM4\n";
        assert_eq!(
            parse(out),
            vec![
                (
                    "sink:alsa_output.pci-0000_00_1f.3.analog-stereo".to_string(),
                    "Built-in Audio Analog Stereo".to_string()
                ),
                (
                    "sink:bluez_output.AC_80_0A.1".to_string(),
                    "WH-1000XM4".to_string()
                ),
            ]
        );
        assert!(parse("").is_empty());
    }

    #[test]
    fn a_sink_points_to_its_card_and_bluetooth_to_none() {
        let sink = |n: u32, name: &str, rest: &str| {
            format!("Sink #{n}\n\tName: {name}\n\tProperties:\n\t\talsa.card_name = \"USB DAC\"\n{rest}\n")
        };
        let out = sink(
            40,
            "alsa_output.usb",
            "\t\talsa.card = \"2\"\n\t\talsa.device = \"0\"\n",
        ) + &sink(41, "bluez_output.AC", "\t\tdevice.api = \"bluez5\"\n")
            + &sink(
                42,
                "alsa_output.hdmi",
                "\t\talsa.device = \"3\"\n\t\talsa.card = \"0\"\n",
            );
        assert_eq!(card(&out, "alsa_output.usb").as_deref(), Some("hw:2,0"));
        assert_eq!(card(&out, "alsa_output.hdmi").as_deref(), Some("hw:0,3"));
        assert_eq!(card(&out, "bluez_output.AC"), None);
        assert_eq!(card(&out, "alsa_output"), None);
    }

    #[test]
    fn the_target_is_set_only_while_the_stream_opens() {
        assert!(Route::to("hw:CARD=PCH,DEV=0").is_none());
        {
            let _r = Route::to("sink:usb_dac");
            for v in VARS {
                assert_eq!(std::env::var(v).as_deref(), Ok("usb_dac"));
            }
        }
        for v in VARS {
            assert!(std::env::var_os(v).is_none());
        }
    }
}
