// Dziennik w ustawieniach (LogsSetting.tsx): próg poziomu i lista z kolorami, odświeżana tylko przy nowych wpisach.
use crate::mono::Mono;
use crate::ui::{SetRow, Settings};
use slint::ComponentHandle;
use std::cell::RefCell;
use zenith_player_lib as zp;

const LEVELS: [(&str, &str); 4] = [
    ("debug", "logsLevelAll"),
    ("info", "logsLevelInfo"),
    ("warn", "logsLevelWarn"),
    ("error", "logsLevelError"),
];
// tyle samo trzyma bufor silnika
const MAX: usize = 1000;

#[derive(Default)]
struct St {
    level: usize,
    seq: u64,
    entries: Vec<(zp::LogLevel, String)>,
    mono: Mono,
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

pub fn level() -> zp::LogLevel {
    use zp::LogLevel::*;
    [Debug, Info, Warn, Error][ST.with(|s| s.borrow().level)]
}

pub fn select_of() -> (Vec<(String, String)>, String) {
    let opts = LEVELS.iter().map(|(v, l)| (v.to_string(), tr(l)));
    (
        opts.collect(),
        LEVELS[ST.with(|s| s.borrow().level)].0.into(),
    )
}

pub fn choose(value: &str) {
    let at = LEVELS.iter().position(|l| l.0 == value).unwrap_or(0);
    ST.with(|s| s.borrow_mut().level = at);
}

fn read() {
    let min = level();
    ST.with(|s| {
        let s = &mut *s.borrow_mut();
        s.seq = zp::diag::last_seq();
        s.entries = zp::native_logs(min, MAX);
        s.entries.reverse();
        s.mono.set(s.entries.iter().map(|e| e.1.as_str()));
    });
}

fn show(top: usize) {
    let Some(w) = crate::settings::window() else {
        return;
    };
    let (total, first, lines) = ST.with(|s| {
        let s = &mut *s.borrow_mut();
        let entries = &s.entries;
        let lines = s
            .mono
            .lines(top, |i| (entries[i].1.as_str(), entries[i].0 as i32));
        (s.mono.len(), s.mono.first(), lines)
    });
    let g = w.global::<Settings>();
    g.set_log_total(total as i32);
    g.set_log_first(first as i32);
    g.set_log_lines(lines);
}

/// Przewinięcie albo zmiana szerokości listy.
pub fn view(top: i32, cols: i32) {
    let (top, cols) = (top.max(0) as usize, cols.max(20) as usize);
    let (resized, left) = ST.with(|s| {
        let mut s = s.borrow_mut();
        (s.mono.resized(cols), s.mono.left(top))
    });
    if resized {
        read();
    }
    if resized || left {
        show(top);
    }
}

fn empty() -> bool {
    ST.with(|s| s.borrow().entries.is_empty())
}

fn note() -> slint::SharedString {
    if empty() {
        tr("logsEmpty").into()
    } else {
        slint::SharedString::new()
    }
}

fn tick() {
    if ST.with(|s| s.borrow().seq) == zp::diag::last_seq() {
        return;
    }
    let was = empty();
    read();
    show(ST.with(|s| s.borrow().mono.top()));
    if was != empty() {
        crate::settings::patch("logs:view", |r| r.note = note());
    }
}

/// Panel: próg poziomu i lista, najnowsze na górze.
pub fn rows() -> Vec<SetRow> {
    crate::settings::while_open("logs", 2000, tick);
    read();
    show(0);
    vec![
        SetRow {
            id: "logs:level".into(),
            name: tr("logsLevel").into(),
            kind: 2,
            value: tr(LEVELS[ST.with(|s| s.borrow().level)].1).into(),
            sub: 1,
            first: true,
            ..Default::default()
        },
        SetRow {
            id: "logs:view".into(),
            kind: 14,
            note: note(),
            sub: 1,
            last: true,
            ..Default::default()
        },
    ]
}

/// Zwinięty panel nie trzyma tysiąca wpisów w pamięci.
pub fn drop_lines() {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.entries = Vec::new();
        s.mono = Mono::default();
    });
    if let Some(w) = crate::settings::window() {
        w.global::<Settings>().set_log_lines(Default::default());
    }
}
