// Panel „Historia odtwarzania”: import z Google Takeout i czyszczenie.
use crate::toast::{self, Tone};
use crate::ui::SetRow;
use std::cell::Cell;
use zenith_player_lib as zp;

thread_local! {
    static BUSY: Cell<bool> = const { Cell::new(false) };
    // pierwszy klik uzbraja na 3 s
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static ARM_TIMER: slint::Timer = slint::Timer::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

/// Dzień w zapisie języka okna, a bez ICU jako RRRR-MM-DD (algorytm civil_from_days).
fn day(ms: i64) -> String {
    crate::icu::date(ms, &zp::innertube::native_lang()).unwrap_or_else(|| iso_day(ms))
}

/// Rok, miesiąc i dzień w strefie systemu.
pub fn civil(ms: i64) -> (i64, i64, i64) {
    let z = (ms / 1000 + crate::ago::local_offset()).div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

pub(crate) fn iso_day(ms: i64) -> String {
    let (y, m, d) = civil(ms);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn rows() -> Vec<SetRow> {
    let sub = |id: &str| SetRow {
        id: format!("play-history:{id}").into(),
        sub: 1,
        kind: 3,
        ..SetRow::default()
    };
    vec![
        SetRow {
            name: tr("historyImport").into(),
            desc: format!("{} takeout.google.com", tr("historyImportDesc")).into(),
            button: tr("historyImportPick").into(),
            disabled: BUSY.get(),
            first: true,
            ..sub("import")
        },
        SetRow {
            name: tr("historyClear").into(),
            desc: tr("historyClearDesc").into(),
            button: tr(if ARMED.get() {
                "confirmClick"
            } else {
                "historyClear"
            })
            .into(),
            armed: ARMED.get(),
            last: true,
            ..sub("clear")
        },
    ]
}

/// Przycisk panelu; `refresh` przerysowuje ustawienia.
pub fn press(id: &str, refresh: fn()) -> bool {
    match id {
        "play-history:import" => import(refresh),
        "play-history:clear" if !ARMED.get() => {
            ARMED.set(true);
            ARM_TIMER.with(|t| {
                t.start(
                    slint::TimerMode::SingleShot,
                    std::time::Duration::from_secs(3),
                    move || {
                        ARMED.set(false);
                        refresh();
                    },
                )
            });
        }
        "play-history:clear" => {
            ARMED.set(false);
            ARM_TIMER.with(slint::Timer::stop);
            let done = zp::db_clear_plays();
            crate::own::reset();
            crate::recent::forget();
            match done {
                Ok(_) => toast::push(&tr("historyCleared"), Tone::Success),
                Err(e) => {
                    zp::diag::warn(format!("[app] history: {e}"));
                    toast::push(&toast::error_text(&e), Tone::Error);
                }
            }
        }
        _ => return false,
    }
    true
}

pub(crate) fn added(r: &zp::TakeoutImported) {
    let text = tr("historyImported")
        .replace("{n}", &r.added.to_string())
        .replace("{from}", &day(r.from.unwrap_or(0)))
        .replace("{to}", &day(r.to.unwrap_or(0)));
    toast::push_for(&text, Tone::Success, 8000);
}

fn import(refresh: fn()) {
    if BUSY.replace(true) {
        return;
    }
    zp::rt::spawn_blocking(move || {
        let got = zp::pick_file_blocking("Google Takeout", &["json", "zip"])
            .map(|p| zp::takeout_import_file(&p));
        let _ = slint::invoke_from_event_loop(move || {
            BUSY.set(false);
            if matches!(got, Some(Ok(_))) {
                crate::own::reset();
            }
            match got {
                None => {}
                Some(Ok(r)) if r.found == 0 => {
                    toast::push_for(&tr("historyImportNone"), Tone::Error, 8000)
                }
                Some(Ok(r)) if r.added > 0 => added(&r),
                Some(Ok(_)) => toast::push_for(&tr("historyImportSame"), Tone::Info, 8000),
                Some(Err(e)) => {
                    zp::diag::warn(format!("[app] takeout: {e}"));
                    toast::push(&toast::error_text(&e), Tone::Error);
                }
            }
            refresh();
        });
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn days_are_civil_dates() {
        // przesunięcie strefy zero w testach nie jest pewne, więc południe UTC
        assert!(super::iso_day(1_700_000_000_000 - 1_700_000_000_000 % 86_400_000 + 43_200_000)
            .starts_with("2023-11-1"));
    }
}
