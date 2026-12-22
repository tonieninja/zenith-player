//! Wgrywanie własnych plików na konto YouTube Music (UploadsBar i podsumowanie z useLibrary.ts).
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Lib};
use serde_json::Value;
use slint::ComponentHandle;
use zenith_player_lib as zp;

/// Okno wyboru plików; wgrywanie idzie potem w tle, a postęp wraca zdarzeniem `uploads`.
pub fn add() {
    let task = zp::rt::spawn(zp::innertube::uploads_native());
    let _ = slint::spawn_local(async move {
        if let Err(e) = task.await.map_err(|e| e.to_string()).and_then(|r| r) {
            toast::push(&toast::error_text(&e), Tone::Error);
        }
    });
}

/// `report` przychodzi dopiero po ostatnim pliku.
pub fn on_event(w: &AppWindow, p: &Value) {
    let lib = w.global::<Lib>();
    let report = &p["report"];
    let n = |k: &str| p[k].as_u64().unwrap_or(0);
    if report.is_null() {
        let text = zp::i18n::current()
            .get("upProgress")
            .replace("{n}", &(n("done") + 1).to_string())
            .replace("{total}", &n("total").to_string())
            .replace("{percent}", &n("percent").to_string());
        lib.set_up_text(text.into());
        lib.set_up_part((n("done") as f32 + n("percent") as f32 / 100.0) / n("total").max(1) as f32);
        return;
    }
    lib.set_up_text("".into());
    let (text, bad) = summary(report, &zp::i18n::current());
    toast::push_for(&text, if bad { Tone::Error } else { Tone::Success }, 8000);
    if report["expired"] == true {
        crate::library::session_expired();
    }
    if report["added"].as_u64() > Some(0) {
        crate::library::uploads_changed();
    }
}

/// uploadSummary: zdania o tym, co się stało, i czy któryś plik nie przeszedł; pusto, gdy nie ma o czym mówić.
fn summary(r: &Value, t: &zp::i18n::Texts) -> (String, bool) {
    let mut out = Vec::new();
    if r["stopped"] == true {
        out.push(t.get("upStopped").to_string());
    }
    for (k, key) in [("added", "upAdded"), ("known", "upKnown")] {
        if let Some(n) = r[k].as_u64().filter(|n| *n > 0) {
            out.push(t.get(key).replace("{n}", &n.to_string()));
        }
    }
    let mut bad = false;
    for (k, key) in [("big", "upBig"), ("failed", "upFailed")] {
        let names: Vec<&str> = r[k].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if !names.is_empty() {
            bad = true;
            let more = if names.len() > 3 { "…" } else { "" };
            let names = names[..names.len().min(3)].join(", ") + more;
            out.push(t.get(key).replace("{names}", &names));
        }
    }
    (out.join(" "), bad)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_report_names_three_files_and_says_nothing_when_nothing_happened() {
        let t = zp::i18n::texts("pl");
        let r = json!({ "added": 2, "known": 0, "big": ["a", "b", "c", "d"], "failed": [], "stopped": true });
        let (text, bad) = summary(&r, &t);
        assert!(bad && text.starts_with(t.get("upStopped")));
        assert!(text.contains("Przesłano: 2.") && text.ends_with("a, b, c…."));
        assert_eq!(summary(&json!({ "added": 0, "known": 0, "big": [], "failed": [] }), &t), (String::new(), false));
    }
}
