//! Podsumowanie: kalendarz słuchania, dni tygodnia, rekordy, własny zakres dat i paragon.
use crate::form::{self, Kind};
use crate::sharecard::receipt;
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Form, MenuItem, RecapHour, RecapTile, Rhythm, RhythmDay, RhythmMonth};
use serde_json::Value;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use zenith_player_lib as zp;

pub type Day = (i32, u32, u32);

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

/// `2026-12-22`; dzień spoza kalendarza odrzuca tak samo jak zły zapis.
pub fn ymd(text: &str) -> Option<Day> {
    let mut p = text.trim().split(['-', '.', '/']);
    let day = (p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?);
    let (y, m, d) = day;
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let long = match m {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let real = (1970..=2100).contains(&y) && (1..=12).contains(&m) && (1..=long).contains(&d);
    (real && p.next().is_none()).then_some(day)
}

/// Granice zakresu w milisekundach, z całym ostatnim dniem.
pub fn bounds(a: Day, b: Day) -> Result<(i64, i64), String> {
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    // półtorej doby po północy to na pewno następny dzień, także przy zmianie czasu
    let next = ymd(&crate::history::iso_day(zp::local_midnight(b.0, b.1, b.2)? + 36 * 3_600_000)).ok_or("bad day")?;
    Ok((zp::local_midnight(a.0, a.1, a.2)?, zp::local_midnight(next.0, next.1, next.2)?))
}

pub fn title(a: Day, b: Day, lang: &str) -> String {
    let day = |d: Day| crate::ago::long_date(lang, d.0, d.1, d.2);
    if a == b { day(a) } else { format!("{} – {}", day(a.min(b)), day(a.max(b))) }
}

/// Odcień dnia 0–4; pierwiastek, żeby jeden rekordowy dzień nie wybielił pozostałych.
fn level(minutes: u64, peak: u64) -> i32 {
    (4.0 * (minutes as f64 / peak.max(1) as f64).sqrt()).ceil() as i32
}

pub fn show(w: &AppWindow, v: &Value, lang: &str) {
    let r = w.global::<Rhythm>();
    let tip = |name: &str, n: u64| {
        let n = crate::icu::grouped(n, lang);
        SharedString::from(tr("recapHourTip").replace("{hour}", name).replace("{n}", &n))
    };
    let days: Vec<(&str, u64)> = list(&v["days"]).iter().filter_map(|d| Some((d[0].as_str()?, d[1].as_u64()?))).collect();
    let peak = days.iter().map(|d| d.1).max().unwrap_or(0);
    let (first, last) = (v["first"].as_str().unwrap_or(""), v["last"].as_str().unwrap_or(""));
    let cell = |(date, n): &(&str, u64)| {
        let (y, m, d) = ymd(date).unwrap_or_default();
        RhythmDay {
            level: if *date > last { -1 } else { level(*n, peak) },
            outside: *date < first,
            tip: tip(&crate::ago::long_date(lang, y, m, d), *n),
            date: (*date).into(),
        }
    };
    r.set_days(ModelRc::new(VecModel::from(days.iter().map(cell).collect::<Vec<_>>())));
    // nazwa stoi nad tygodniem z pierwszym dniem miesiąca; na samym początku nie ma na nią miejsca
    let month = |(i, (date, _)): (usize, &(&str, u64))| {
        let (_, m, d) = ymd(date)?;
        (d == 1 && *date <= last && i > 0).then(|| RhythmMonth { col: (i / 7) as i32, name: crate::ago::month(lang, m).into() })
    };
    r.set_months(ModelRc::new(VecModel::from(days.iter().enumerate().filter_map(month).collect::<Vec<_>>())));
    let week: Vec<u64> = list(&v["weekdays"]).iter().filter_map(Value::as_u64).collect();
    let peak = week.iter().copied().max().unwrap_or(0).max(1);
    // 5 stycznia 1970 to poniedziałek
    let bar = |(i, n): (usize, &u64)| RecapHour {
        part: *n as f32 / peak as f32,
        tip: tip(crate::ago::weekday(1970, 1, 5 + i as u32, lang), *n),
    };
    r.set_week(ModelRc::new(VecModel::from(week.iter().enumerate().map(bar).collect::<Vec<_>>())));
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

pub fn clear(w: &AppWindow) {
    let r = w.global::<Rhythm>();
    r.set_days(ModelRc::default());
    r.set_months(ModelRc::default());
    r.set_week(ModelRc::default());
}

/// Kafle rekordów obok najdłuższej serii i dnia z największą ilością muzyki.
pub fn records(v: &Value, lang: &str) -> Vec<RecapTile> {
    let day = |b: &Value| {
        let (y, m, d) = b["date"].as_str().and_then(ymd)?;
        // w wąskim kafelku data łamałaby się po numerze dnia
        Some(crate::ago::long_date(lang, y, m, d).replace(' ', "\u{a0}"))
    };
    let n = |b: &Value| crate::icu::grouped(b["n"].as_u64().unwrap_or(0), lang);
    let tile = |value: String, key: &str, b: &Value| {
        let label = format!("{}\n{}", tr(key).replace("{n}", &n(b)), day(b)?);
        Some(RecapTile { value: value.into(), label: label.into(), small: true })
    };
    let (session, repeat) = (&v["session"], &v["repeat"]);
    [
        tile(tr("recapMin").replace("{n}", &n(session)), "recapSession", session),
        tile(repeat["title"].as_str().unwrap_or("").to_string(), "recapRepeat", repeat),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Okno z polami „Od” i „Do”.
pub fn ask(w: &AppWindow, now: Option<(Day, Day)>) {
    let iso = |d: Day| format!("{:04}-{:02}-{:02}", d.0, d.1, d.2);
    let today = zp::today_local().unwrap_or((2026, 1, 1));
    let (a, b) = now.unwrap_or(((today.0, today.1, 1), today));
    let field = |key: &str, d: Day| form::field(key, iso(d), iso(today), false);
    form::show(w, Kind::Range, &Value::Null, tr("recapRange"), vec![field("recapFrom", a), field("recapTo", b)]);
    let f = w.global::<Form>();
    f.set_left(tr("npCancel").into());
    f.set_ok(tr("recapShow").into());
    f.set_open(true);
}

/// Zły dzień zaznacza swoje pole i wyłącza „Pokaż”.
pub fn check(w: &AppWindow) {
    let days: Vec<Option<Day>> = form::values().iter().map(|t| ymd(t)).collect();
    for (i, d) in days.iter().enumerate() {
        form::set_field(w, i, |f| f.bad = d.is_none());
    }
    w.global::<Form>().set_ok_off(days.iter().any(Option::is_none));
}

pub fn submit(w: &AppWindow) {
    if let [Some(a), Some(b)] = form::values().iter().map(|t| ymd(t)).collect::<Vec<_>>()[..] {
        form::close(w);
        crate::recap::range(w, a, b);
    }
}

/// Paragon: obraz do schowka albo do pliku tam, gdzie wskaże słuchacz.
fn receipt_menu(w: &AppWindow, anchor: [f32; 4]) {
    let item = |key: &str, label: &str| MenuItem { key: key.into(), label: tr(label).into(), ..MenuItem::default() };
    let items = vec![item("copy", "shareCardCopy"), item("save", "shareCardPng")];
    crate::menu::open(w, "receipt", anchor, items, |w, key| {
        let (task, title) = crate::recap::read_again(w);
        let copy = key == "copy";
        let _ = slint::spawn_local(async move {
            let drawn = task.await.map_err(|e| e.to_string()).and_then(|v| v).and_then(|v| receipt::texts(&v, &title));
            let done = zp::rt::spawn_blocking(move || receipt::finish(drawn?, copy, &title)).await;
            match done.map_err(|e| e.to_string()).and_then(|r| r) {
                Ok(None) if copy => toast::push(&tr("shareCardCopied"), Tone::Success),
                Ok(None) => {}
                Ok(Some(path)) => toast::push_for(&tr("pmExportSaved").replace("{path}", &path), Tone::Success, 6000),
                Err(e) => {
                    zp::diag::warn(format!("[app] receipt: {e}"));
                    toast::push(&tr("recapCardFailed"), Tone::Error);
                }
            }
        });
    });
}

pub fn install(w: &AppWindow) {
    let r = w.global::<Rhythm>();
    let weak = w.as_weak();
    r.on_receipt(move |x, y, aw, h| {
        if let Some(w) = weak.upgrade() {
            receipt_menu(&w, [x, y, aw, h]);
        }
    });
    let weak = w.as_weak();
    r.on_pick(move |a, b| {
        if let (Some(w), Some(a), Some(b)) = (weak.upgrade(), ymd(&a), ymd(&b)) {
            crate::recap::range(&w, a, b);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_real_days_and_shades_keep_quiet_days_visible() {
        assert_eq!(ymd(" 2028-02-29"), Some((2028, 2, 29)));
        assert_eq!([ymd("2026-02-29"), ymd("2026-13-01"), ymd("22.12.2026"), ymd("2026-1"), ymd("")], [None; 5]);
        assert_eq!([0, 1, 50, 100].map(|n| level(n, 100)), [0, 1, 3, 4]);
        assert_eq!(level(0, 0), 0);
    }

    #[test]
    fn a_range_covers_its_last_day_and_takes_either_order() {
        let (a, b) = bounds((2026, 3, 31), (2026, 3, 28)).unwrap();
        // w środku jest zmiana czasu, więc cztery dni mają od 95 do 97 godzin
        assert!((95..=97).contains(&((b - a) / 3_600_000)), "{}", b - a);
    }
}
