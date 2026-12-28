// Inteligentne playlisty: nazwy reguł, okno edycji i sprawdzanie tempa.
use crate::form::{self, field, Kind};
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Form, Lib, MenuItem};
use serde_json::{json, Value};
use slint::{ComponentHandle, SharedString};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use zenith_player_lib::{self as zp, native_audio as na};

// 1000 zamiast nieskończoności, jak w bazie z 4.x
const TEMPOS: [(u32, u32); 4] = [(0, 90), (90, 120), (120, 150), (150, 1000)];
const LIMITS: [i64; 4] = [25, 50, 100, 200];
const PICKS: [&str; 3] = ["most", "forgotten", "added"];
// pola okna: sześć list wyboru, potem teksty; nazwa zawsze ostatnia
const LABELS: [&str; 11] = [
    "smartPick", "smartPeriod", "smartTempo", "smartGenre", "smartLimit", "smartInclude", "typeArtist", "smartWord",
    "smartYearFrom", "smartYearTo", "smartName",
];
const SELECTS: usize = 6;
const NAME: usize = LABELS.len() - 1;
/// Pola z rokiem: tylko cyfry.
pub const YEARS: [usize; 2] = [8, 9];
/// Główne gatunki Deezera w kolejności napisów z `smartGenres`.
#[rustfmt::skip]
const GENRES: [&str; 21] = [
    "Pop", "Rap/Hip Hop", "Rock", "Dance", "Electro", "Alternative", "R&B", "Soul & Funk", "Metal", "Jazz", "Blues",
    "Reggae", "Folk", "Classical", "Films/Games", "Latin Music", "Brazilian Music", "African Music", "Asian Music",
    "Indian Music", "Kids",
];
// Intl.NumberFormat (unit, long) dla jedynych okresów, które reguła zna: 7, 30, 90, 180 i 365 dni
#[rustfmt::skip]
const PERIODS: [(&str, [&str; 5]); 28] = [
    ("en", ["7 days", "1 month", "3 months", "6 months", "1 year"]),
    ("pl", ["7 dni", "1 miesiąc", "3 miesiące", "6 miesięcy", "1 rok"]),
    ("de", ["7 Tage", "1 Monat", "3 Monate", "6 Monate", "1 Jahr"]),
    ("es", ["7 días", "1 mes", "3 meses", "6 meses", "1 año"]),
    ("fr", ["7 jours", "1 mois", "3 mois", "6 mois", "1 an"]),
    ("pt-BR", ["7 dias", "1 mês", "3 meses", "6 meses", "1 ano"]),
    ("it", ["7 giorni", "1 mese", "3 mesi", "6 mesi", "1 anno"]),
    ("nl", ["7 dagen", "1 maand", "3 maanden", "6 maanden", "1 jaar"]),
    ("tr", ["7 gün", "1 ay", "3 ay", "6 ay", "1 yıl"]),
    ("ru", ["7 дней", "1 месяц", "3 месяца", "6 месяцев", "1 год"]),
    ("uk", ["7 днів", "1 місяць", "3 місяці", "6 місяців", "1 рік"]),
    ("ar", ["7 أيام", "شهر واحد", "3 أشهر", "6 أشهر", "سنة واحدة"]),
    ("hi", ["7 दिन", "1 महीना", "3 महीने", "6 महीने", "1 साल"]),
    ("id", ["7 hari", "1 bulan", "3 bulan", "6 bulan", "1 tahun"]),
    ("vi", ["7 ngày", "1 tháng", "3 tháng", "6 tháng", "1 năm"]),
    ("th", ["7 วัน", "1 เดือน", "3 เดือน", "6 เดือน", "1 ปี"]),
    ("ja", ["7日間", "1か月", "3か月", "6か月", "1年"]),
    ("ko", ["7일", "1개월", "3개월", "6개월", "1년"]),
    ("zh-CN", ["7天", "1个月", "3个月", "6个月", "1年"]),
    ("zh-TW", ["7 天", "1 個月", "3 個月", "6 個月", "1 年"]),
    ("cs", ["7 dní", "1 měsíc", "3 měsíce", "6 měsíců", "1 rok"]),
    ("hu", ["7 nap", "1 hónap", "3 hónap", "6 hónap", "1 év"]),
    ("ro", ["7 zile", "1 lună", "3 luni", "6 luni", "1 an"]),
    ("sv", ["7 dagar", "1 månad", "3 månader", "6 månader", "1 år"]),
    ("el", ["7 ημέρες", "1 μήνας", "3 μήνες", "6 μήνες", "1 έτος"]),
    ("da", ["7 dage", "1 måned", "3 måneder", "6 måneder", "1 år"]),
    ("nb", ["7 dager", "1 måned", "3 måneder", "6 måneder", "1 år"]),
    ("fi", ["7 päivää", "1 kuukausi", "3 kuukautta", "6 kuukautta", "1 vuosi"]),
];

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn days_for(pick: &str) -> &'static [i64] {
    if pick == "forgotten" {
        &[30, 90, 180, 365]
    } else {
        &[7, 30, 90, 365, 0]
    }
}

fn period(days: i64, lang: &str) -> String {
    let words = &PERIODS.iter().find(|p| p.0 == lang).unwrap_or(&PERIODS[0]).1;
    match days {
        0 => zp::i18n::texts(lang).get("recapAll").to_string(),
        30 => words[1].into(),
        90 => words[2].into(),
        180 => words[3].into(),
        365 => words[4].into(),
        n => words[0].replace('7', &n.to_string()),
    }
}

fn words(key: &str, lang: &str) -> Vec<String> {
    zp::i18n::texts(lang).get(key).split('|').map(str::to_string).collect()
}

fn tempo_label(i: usize, lang: &str) -> String {
    let range = match TEMPOS[i] {
        (0, to) => format!("< {to}"),
        (from, 1000) => format!("> {from}"),
        (from, to) => format!("{from}–{to}"),
    };
    format!("{} ({range} BPM)", words("smartTempos", lang).get(i).map_or("", |s| s))
}

fn tempo_of(rule: &Value) -> Option<usize> {
    let from = rule["bpm"][0].as_f64()?;
    TEMPOS.iter().position(|t| f64::from(t.0) == from)
}

fn genre_of(rule: &Value) -> Option<usize> {
    let g = rule["genre"].as_str()?;
    GENRES.iter().position(|x| *x == g)
}

/// Pozycja z `smartKinds`: wszystkie, polubione, bez pomijanych, polubione bez pomijanych.
fn kind_of(rule: &Value) -> usize {
    usize::from(rule["liked"] == true) + 2 * usize::from(rule["noSkips"] == true)
}

/// Lata reguły jako teksty pól; otwarty koniec to puste pole.
fn years_of(rule: &Value) -> [String; 2] {
    let year = |i: usize| rule["years"][i].as_u64().filter(|y| (1..9999).contains(y));
    [0, 1].map(|i| year(i).map(|y| y.to_string()).unwrap_or_default())
}

fn years_label(rule: &Value) -> Option<String> {
    match years_of(rule).each_ref().map(String::as_str) {
        ["", ""] => None,
        [from, ""] => Some(format!("{from}–")),
        ["", to] => Some(format!("–{to}")),
        [from, to] if from == to => Some(from.into()),
        [from, to] => Some(format!("{from}–{to}")),
    }
}

/// Pola tekstowe okna jako część reguły; puste nic nie ograniczają, a zamienione lata się prostują.
fn typed_into(rule: &mut Value, texts: &[String]) {
    let text = |i: usize| texts.get(i).map(|t| t.trim()).filter(|t| !t.is_empty());
    rule["artist"] = json!(text(6));
    rule["word"] = json!(text(7));
    let year = |i: usize| text(i).and_then(|t| t.parse::<u32>().ok());
    rule["years"] = match (year(YEARS[0]), year(YEARS[1])) {
        (None, None) => Value::Null,
        (Some(a), Some(b)) => json!([a.min(b), a.max(b)]),
        (a, b) => json!([a.unwrap_or(0), b.unwrap_or(9999)]),
    };
}

fn pick_key(pick: &str) -> &'static str {
    match pick {
        "forgotten" => "smartForgotten",
        "added" => "libSortAdded",
        _ => "libSortPlays",
    }
}

/// Nazwa listy z samej reguły, gdy użytkownik nie wpisze własnej.
fn rule_name(rule: &Value, lang: &str) -> String {
    let pick = pick_key(rule["pick"].as_str().unwrap_or("")).to_string();
    let days = rule["days"].as_i64().unwrap_or(0);
    [
        Some(zp::i18n::texts(lang).get(&pick).to_string()),
        (days > 0).then(|| period(days, lang)),
        tempo_of(rule).and_then(|i| words("smartTempos", lang).get(i).cloned()),
        genre_of(rule).and_then(|i| words("smartGenres", lang).get(i).cloned()),
        rule["artist"].as_str().map(str::to_string),
        rule["word"].as_str().map(str::to_string),
        years_label(rule),
        words("smartKinds", lang).get(kind_of(rule)).filter(|_| kind_of(rule) > 0).cloned(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

/// Reguła z tempem, gatunkiem albo rokiem zna tylko utwory już sprawdzone.
fn needs_check(rule: &Value) -> bool {
    ["bpm", "genre", "years"].iter().any(|k| !rule[*k].is_null())
}

thread_local! {
    static EDIT: RefCell<(Option<i64>, Value)> = const { RefCell::new((None, Value::Null)) };
    // reguła zapisana przed chwilą sprawdza sama, bo inaczej nowa lista byłaby pusta
    static JUST: Cell<Option<i64>> = const { Cell::new(None) };
}

/// Nowa playlista z reguły albo zmiana istniejącej (`{id, name, rule}`).
pub fn open(w: &AppWindow, coll: Option<&Value>) {
    let lang = zp::innertube::native_lang();
    let rule = coll
        .map(|c| c["rule"].clone())
        .unwrap_or_else(|| json!({ "pick": "most", "days": 30, "bpm": null, "genre": null, "limit": 50 }));
    // nazwa wzięta z reguły zmienia się razem z nią, a własna zostaje
    let name = coll
        .and_then(|c| c["name"].as_str())
        .filter(|n| *n != rule_name(&rule, &lang))
        .unwrap_or("")
        .to_string();
    let [from, to] = years_of(&rule);
    let texts = [text(&rule, "artist"), text(&rule, "word"), from, to, name];
    let fields = LABELS
        .iter()
        .enumerate()
        .map(|(i, l)| crate::ui::FormField {
            select: i < SELECTS,
            ..field(l, texts.get(i.wrapping_sub(SELECTS)).cloned().unwrap_or_default(), String::new(), false)
        })
        .collect();
    form::show(w, Kind::Smart, &Value::Null, tr(if coll.is_some() { "smartEdit" } else { "smartNew" }), fields);
    EDIT.with(|e| *e.borrow_mut() = (coll.and_then(|c| c["id"].as_i64()), rule));
    let f = w.global::<Form>();
    f.set_width(560.0);
    f.set_cols(2);
    f.set_smart(true);
    f.set_ok(tr("libSave").into());
    refresh(w);
    f.set_open(true);
}

fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

/// Wpisany wykonawca, słowo albo rok zmienia też podpowiadaną nazwę.
pub fn typed(w: &AppWindow) {
    EDIT.with(|e| typed_into(&mut e.borrow_mut().1, &form::values()));
    refresh(w);
}

fn refresh(w: &AppWindow) {
    let lang = zp::innertube::native_lang();
    let rule = EDIT.with(|e| e.borrow().1.clone());
    let pick = rule["pick"].as_str().unwrap_or("most");
    let any = || tr("smartAny");
    let shown = [
        tr(pick_key(pick)),
        period(rule["days"].as_i64().unwrap_or(0), &lang),
        tempo_of(&rule).map_or_else(any, |i| tempo_label(i, &lang)),
        genre_of(&rule).and_then(|i| words("smartGenres", &lang).get(i).cloned()).unwrap_or_else(any),
        rule["limit"].to_string(),
        words("smartKinds", &lang).get(kind_of(&rule)).cloned().unwrap_or_default(),
    ];
    for (i, text) in shown.iter().enumerate() {
        form::set_field(w, i, |f| f.value = text.into());
    }
    let label = tr(if pick == "forgotten" { "smartUnheard" } else { "smartPeriod" });
    form::set_field(w, 1, |f| f.label = label.as_str().into());
    let auto = rule_name(&rule, &lang);
    form::set_field(w, NAME, |f| f.hint = auto.as_str().into());
    let note = if needs_check(&rule) { tr("smartCheckNote") } else { String::new() };
    w.global::<Form>().set_note(note.into());
}

/// Lista rozwijana pola `i`: pozycje jako (napis, wartość reguły).
pub fn options(w: &AppWindow, i: i32, anchor: [f32; 4]) {
    let lang = zp::innertube::native_lang();
    let rule = EDIT.with(|e| e.borrow().1.clone());
    let (key, list): (&str, Vec<(String, Value)>) = match i {
        0 => ("pick", PICKS.iter().map(|p| (tr(pick_key(p)), json!(p))).collect()),
        1 => {
            let days = days_for(rule["pick"].as_str().unwrap_or(""));
            ("days", days.iter().map(|d| (period(*d, &lang), json!(d))).collect())
        }
        2 => {
            let tempos = (0..TEMPOS.len()).map(|i| (tempo_label(i, &lang), json!([TEMPOS[i].0, TEMPOS[i].1])));
            ("bpm", std::iter::once((tr("smartAny"), Value::Null)).chain(tempos).collect())
        }
        3 => {
            let genres = words("smartGenres", &lang).into_iter().zip(GENRES).map(|(l, g)| (l, json!(g)));
            ("genre", std::iter::once((tr("smartAny"), Value::Null)).chain(genres).collect())
        }
        4 => ("limit", LIMITS.iter().map(|n| (n.to_string(), json!(n))).collect()),
        5 => ("kind", words("smartKinds", &lang).into_iter().enumerate().map(|(i, l)| (l, json!(i))).collect()),
        _ => return,
    };
    let now = match key {
        "bpm" => tempo_of(&rule).map_or(0, |i| i + 1),
        "kind" => kind_of(&rule),
        _ => list.iter().position(|(_, v)| *v == rule[key]).unwrap_or(0),
    };
    let items = list
        .iter()
        .enumerate()
        .map(|(n, (label, _))| MenuItem {
            key: n.to_string().into(),
            section: SharedString::new(),
            label: label.into(),
            hint: SharedString::new(),
            mark: n == now,
            danger: false,
        })
        .collect();
    crate::menu::open(w, "form", anchor, items, move |w, n| {
        let Some((_, v)) = n.parse::<usize>().ok().and_then(|n| list.get(n)) else { return };
        EDIT.with(|e| {
            let rule = &mut e.borrow_mut().1;
            if key == "kind" {
                let kind = v.as_u64().unwrap_or(0);
                (rule["liked"], rule["noSkips"]) = (json!(kind & 1 != 0), json!(kind & 2 != 0));
                return;
            }
            rule[key] = v.clone();
            if key == "pick" && !days_for(v.as_str().unwrap_or("")).contains(&rule["days"].as_i64().unwrap_or(-1)) {
                rule["days"] = json!(90);
            }
        });
        refresh(w);
    });
}

pub fn save(w: &AppWindow) {
    EDIT.with(|e| typed_into(&mut e.borrow_mut().1, &form::values()));
    let (id, mut rule) = EDIT.with(|e| e.borrow().clone());
    let own = form::values().last().map(|n| n.trim().to_string()).unwrap_or_default();
    w.global::<Form>().set_busy(true);
    let task = zp::rt::spawn_blocking(move || {
        rule["artist"] = json!(rule["artist"].as_str().map(zp::smart_artist));
        let name = if own.is_empty() { rule_name(&rule, &zp::innertube::native_lang()) } else { own };
        let rule = serde_json::from_value::<zp::SmartRule>(rule).map_err(|e| e.to_string())?;
        zp::lib_collection_save(id, name, Some(rule))
    });
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        let Some(w) = weak.upgrade() else { return };
        w.global::<Form>().set_busy(false);
        match got {
            Ok(id) => {
                form::close(&w);
                JUST.set(Some(id));
                crate::library::refresh_shelf();
                crate::library::open_library(&w, "collections", Some(&format!("lib:{id}")));
            }
            Err(e) => toast::push(&toast::error_text(&e), Tone::Error),
        }
    });
}

/// „Tylko polubione” zna też serca spoza ocen w bazie: przeniesione listy i polubione na koncie.
pub async fn liked_ready(rule: &Value) {
    if rule["liked"] != true {
        return;
    }
    let ids = crate::autodl::favorites().await.iter().map(|t| text(t, "id")).collect();
    let _ = zp::rt::spawn_blocking(move || zp::smart_liked(ids)).await;
}

#[derive(Default)]
struct Pending {
    // id i reguła otwartej listy; zmieniona reguła to inne utwory do sprawdzenia
    key: String,
    id: i64,
    tempo: bool,
    genre: bool,
    year: bool,
    list: Vec<Value>,
    checking: Option<(usize, usize)>,
}

thread_local! {
    static ST: RefCell<Pending> = RefCell::default();
}

// numer bieżącego sprawdzania; wątki starszego kończą po swoim utworze
static RUN: AtomicU64 = AtomicU64::new(0);

/// Lista na ekranie: kolekcja z regułą, która wymaga sprawdzenia, albo cokolwiek innego (None).
pub fn page(w: &AppWindow, coll: Option<&Value>) {
    let coll = coll.filter(|c| needs_check(&c["rule"]));
    let key = coll.map(|c| format!("{}{}", c["id"], c["rule"])).unwrap_or_default();
    if ST.with(|s| s.borrow().key == key) {
        return;
    }
    RUN.fetch_add(1, Ordering::Relaxed);
    let id = coll.and_then(|c| c["id"].as_i64()).unwrap_or(0);
    ST.with(|s| {
        *s.borrow_mut() = Pending {
            key,
            id,
            tempo: coll.is_some_and(|c| !c["rule"]["bpm"].is_null()),
            genre: coll.is_some_and(|c| !c["rule"]["genre"].is_null()),
            year: coll.is_some_and(|c| !c["rule"]["years"].is_null()),
            ..Pending::default()
        }
    });
    notice(w);
    if coll.is_some() {
        load(w, JUST.take() == Some(id));
    }
}

fn load(w: &AppWindow, start: bool) {
    let (key, id) = ST.with(|s| (s.borrow().key.clone(), s.borrow().id));
    let task = zp::rt::spawn_blocking(move || zp::lib_smart_pending(id));
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        let list = task.await.ok().and_then(Result::ok).unwrap_or_default();
        let list = serde_json::to_value(list).unwrap_or_default().as_array().cloned().unwrap_or_default();
        let Some(w) = weak.upgrade().filter(|_| ST.with(|s| s.borrow().key == key)) else { return };
        let any = !list.is_empty();
        ST.with(|s| s.borrow_mut().list = list);
        if start && any {
            check(&w);
        }
        notice(&w);
    });
}

fn notice(w: &AppWindow) {
    let (n, checking) = ST.with(|s| (s.borrow().list.len(), s.borrow().checking));
    let lib = w.global::<Lib>();
    let text = match checking {
        Some((done, total)) => tr("queueSortProgress")
            .replace("{done}", &done.to_string())
            .replace("{total}", &total.to_string()),
        None if n > 0 => tr("smartPending").replace("{n}", &n.to_string()),
        None => String::new(),
    };
    lib.set_notice(text.into());
    lib.set_notice_btn(tr(if checking.is_some() { "smartStop" } else { "smartCheck" }).into());
    lib.set_notice_hint(if checking.is_some() { String::new() } else { tr("smartCheckNote") }.into());
}

/// Przycisk paska: „Sprawdź” albo „Zatrzymaj”.
pub fn toggle(w: &AppWindow) {
    if ST.with(|s| s.borrow().checking.is_none()) {
        check(w);
        return notice(w);
    }
    RUN.fetch_add(1, Ordering::Relaxed);
    ST.with(|s| s.borrow_mut().checking = None);
    notice(w);
    crate::library::reload();
    load(w, false);
}

fn check(w: &AppWindow) {
    let run = RUN.fetch_add(1, Ordering::Relaxed) + 1;
    let (part, tempo, genre, year) = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.checking = Some((0, s.list.len()));
        (Arc::new(s.list.clone()), s.tempo, s.genre, s.year)
    });
    let (next, weak) = (Arc::new(AtomicUsize::new(0)), w.as_weak());
    zp::rt::spawn(async move {
        // trzy naraz: każdy utwór to pobranie minuty dźwięku albo dwa zapytania do Deezera
        let workers: Vec<_> = (0..3)
            .map(|_| {
                let (part, next, weak) = (part.clone(), next.clone(), weak.clone());
                zp::rt::spawn(async move {
                    while RUN.load(Ordering::Relaxed) == run {
                        let Some(t) = part.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                        let text = |k: &str| t[k].as_str().unwrap_or("").to_string();
                        let (id, artist, title) = (text("id"), text("artist"), text("title"));
                        let song = (genre || year).then_some((artist.as_str(), title.as_str()));
                        // nieudany utwór zostaje na liście do sprawdzenia
                        let _ = na::feel(&id, t["durationSec"].as_f64().unwrap_or(0.0), tempo, song, year).await;
                        let _ = weak.upgrade_in_event_loop(move |w| step(&w, run));
                    }
                })
            })
            .collect();
        for w in workers {
            let _ = w.await;
        }
        let _ = weak.upgrade_in_event_loop(move |w| {
            if RUN.load(Ordering::Relaxed) == run {
                ST.with(|s| s.borrow_mut().checking = None);
                crate::library::reload();
                load(&w, false);
            }
        });
    });
}

fn step(w: &AppWindow, run: u64) {
    if RUN.load(Ordering::Relaxed) != run {
        return;
    }
    let done = ST.with(|s| {
        let mut s = s.borrow_mut();
        let (done, total) = s.checking.unwrap_or_default();
        s.checking = Some((done + 1, total));
        done + 1
    });
    notice(w);
    if done.is_multiple_of(5) {
        crate::library::reload();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_names_genres_tempos_and_periods() {
        for (lang, _) in PERIODS {
            assert_eq!(words("smartGenres", lang).len(), GENRES.len(), "{lang}");
            assert_eq!(words("smartTempos", lang).len(), TEMPOS.len(), "{lang}");
        }
        let rule = json!({ "pick": "most", "days": 90, "bpm": [120, 150], "genre": "Rock", "limit": 50 });
        assert_eq!(rule_name(&rule, "en"), "Most played · 3 months · Fast · Rock");
        let all = json!({ "pick": "most", "days": 0, "bpm": null, "genre": null, "limit": 50 });
        assert_eq!(rule_name(&all, "pl"), "Najczęściej grane");
        assert_eq!(period(365, "pl"), "1 rok");
        assert_eq!(tempo_label(0, "en"), "Slow (< 90 BPM)");
        assert!(serde_json::from_value::<zp::SmartRule>(rule).is_ok());
    }

    #[test]
    fn typed_fields_become_a_rule_and_come_back() {
        let mut rule = json!({ "pick": "added", "days": 0, "bpm": null, "genre": null, "limit": 50, "noSkips": true });
        let mut texts = vec![String::new(); LABELS.len()];
        typed_into(&mut rule, &texts);
        assert!(rule["years"].is_null() && rule["artist"].is_null() && !needs_check(&rule));
        (texts[6], texts[8], texts[9]) = (" Air ".into(), "2009".into(), "1999".into());
        typed_into(&mut rule, &texts);
        assert_eq!((&rule["artist"], &rule["years"]), (&json!("Air"), &json!([1999, 2009])));
        assert_eq!(years_label(&rule).as_deref(), Some("1999–2009"));
        assert!(needs_check(&rule) && rule_name(&rule, "en").contains(" · Air · 1999–2009 · "));
        texts[9].clear();
        typed_into(&mut rule, &texts);
        assert_eq!((years_of(&rule), years_label(&rule)), (["2009".into(), String::new()], Some("2009–".into())));
        assert!(serde_json::from_value::<zp::SmartRule>(rule).is_ok_and(|r| r.no_skips && !r.liked));
    }
}
