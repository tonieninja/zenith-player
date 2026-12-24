// Komentarze spod filmu w „Co gra”: strony, kolejność, odpowiedzi, awatary i czasy, które przewijają utwór.
use crate::covers;
use crate::ui::{AppWindow, ComRow, Comments, Now, Playing};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, StyledText, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use zenith_player_lib as zp;
use zenith_player_lib::{cover_cache, native_audio::headless};

/// Dłuższy komentarz zaczyna zwinięty; liczone w jednostkach UTF-16 jak `length` w JS.
const LONG: usize = 320;
const AVATAR: f32 = 28.0;

struct Reply {
    c: Value,
    open: bool,
}

#[derive(Default)]
struct Thread {
    c: Value,
    open: bool,
    replies: Option<Vec<Reply>>,
    next: Option<String>,
    busy: bool,
    failed: bool,
}

#[derive(Default)]
struct St {
    id: String,
    // nowy utwór albo nowa kolejność unieważnia odpowiedzi w drodze; `gen` także strony
    epoch: u64,
    gen: u64,
    loaded: bool,
    note: Option<String>,
    count: String,
    sorts: Vec<String>,
    sort: i32,
    threads: Vec<Thread>,
    next: Option<String>,
    // ostatnie pytanie (token, czy dokleić): po błędzie idzie jeszcze raz takie samo
    last: (Option<String>, bool),
    busy: bool,
    failed: bool,
    avatars: HashMap<String, Image>,
    asked: HashSet<String>,
    row_urls: Vec<String>,
}

thread_local! {
    static ST: Box<RefCell<St>> = Box::default();
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::new(slint::Weak::default());
    static ROWS: Rc<VecModel<ComRow>> = Rc::new(VecModel::default());
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|x| *x.borrow_mut() = w.as_weak());
    let c = w.global::<Comments>();
    c.set_rows(ModelRc::from(ROWS.with(Rc::clone)));
    c.on_open(|| with_window(ensure));
    c.on_pick_sort(|i| {
        let token = ST.with(|s| {
            let mut s = s.borrow_mut();
            s.sort = i;
            s.sorts.get(i.max(0) as usize).cloned()
        });
        if token.is_some() {
            load(token, false);
        }
    });
    c.on_more(|| {
        let next = ST.with(|s| {
            let s = s.borrow();
            (!s.busy && !s.failed).then(|| s.next.clone()).flatten()
        });
        if next.is_some() {
            load(next, true);
        }
    });
    c.on_retry(|| {
        let (token, add) = ST.with(|s| s.borrow().last.clone());
        load(token, add);
    });
    c.on_toggle(|t, r| {
        ST.with(|s| {
            let mut s = s.borrow_mut();
            let Some(th) = s.threads.get_mut(t.max(0) as usize) else {
                return;
            };
            match th.replies.as_mut().and_then(|v| v.get_mut(r as usize)) {
                Some(rep) if r >= 0 => rep.open = !rep.open,
                _ => th.open = !th.open,
            }
        });
        render();
    });
    c.on_replies(|t| {
        let t = t.max(0) as usize;
        let token = ST.with(|s| {
            let mut s = s.borrow_mut();
            let th = s.threads.get_mut(t)?;
            if th.replies.take().is_some() {
                th.next = None;
                return None;
            }
            th.c["thread"].as_str().map(str::to_string)
        });
        match token {
            Some(token) => load_replies(t, token),
            None => render(),
        }
    });
    c.on_more_replies(|t| {
        let t = t.max(0) as usize;
        let token = ST.with(|s| s.borrow().threads.get(t).and_then(|th| th.next.clone()));
        if let Some(token) = token {
            load_replies(t, token);
        }
    });
    c.on_seek(|link| {
        if let Some(t) = link.strip_prefix('t').and_then(|t| t.parse::<f64>().ok()) {
            headless::api_command(&json!({ "cmd": "seek", "value": t }));
            crate::player::poke();
        }
    });
}

/// Nowy utwór: komentarze poprzedniego znikają, a otwarta zakładka pyta od razu.
pub fn on_track(w: &AppWindow, id: &str) {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let (epoch, gen) = (s.epoch + 1, s.gen + 1);
        *s = St {
            id: id.to_string(),
            epoch,
            gen,
            ..St::default()
        };
    });
    render();
    ensure(w);
}

/// Czas z komentarza jest linkiem tylko w granicach utworu, a jego długość bywa znana dopiero po starcie.
pub fn on_duration() {
    if ST.with(|s| !s.borrow().threads.is_empty()) {
        render();
    }
}

/// Pierwsza strona przy otwartej zakładce; gotowa zostaje, nieudana idzie jeszcze raz.
pub fn ensure(w: &AppWindow) {
    if w.global::<Playing>().get_tab() != "comments" || w.global::<crate::ui::Nav>().get_tab() != "player" {
        return;
    }
    let (id, go) = ST.with(|s| {
        let s = s.borrow();
        (s.id.clone(), !s.loaded && !s.busy)
    });
    if id.is_empty() || !go {
        return;
    }
    if !crate::playerview::video_id(&id) {
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.loaded = true;
            s.note = Some(tr("commentsNone"));
        });
        return render();
    }
    load(None, false);
}

fn load(token: Option<String>, add: bool) {
    let (id, gen, epoch) = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.gen += 1;
        if !add {
            s.epoch += 1;
        }
        s.busy = true;
        s.failed = false;
        s.last = (token.clone(), add);
        (s.id.clone(), s.gen, s.epoch)
    });
    render();
    zp::rt::spawn(async move {
        let res = zp::comments::comments_native(id, token).await;
        let _ = slint::invoke_from_event_loop(move || {
            let fresh = ST.with(|s| {
                let mut s = s.borrow_mut();
                if s.gen != gen {
                    return false;
                }
                s.busy = false;
                match res {
                    Ok(p) => s.apply(p, add, epoch),
                    Err(_) => s.failed = true,
                }
                true
            });
            if fresh {
                render();
            }
        });
    });
}

impl St {
    /// Kolejne strony nie niosą nagłówka z liczbą i kolejnością, więc zostają z pierwszej.
    fn apply(&mut self, p: Value, add: bool, epoch: u64) {
        if let Some(count) = p["count"].as_str() {
            self.count = count.to_string();
        }
        let sorts: Vec<String> = p["sorts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s.as_str().map(str::to_string))
            .collect();
        if !sorts.is_empty() {
            self.sorts = sorts;
        }
        let fresh = p["comments"].as_array().cloned().unwrap_or_default();
        if !add || self.epoch != epoch {
            self.threads.clear();
            // odpowiedzi zamówione pod starą listą trafiłyby pod inny komentarz
            self.epoch += 1;
        }
        self.threads.extend(fresh.into_iter().map(|c| Thread {
            c,
            ..Thread::default()
        }));
        self.next = p["next"].as_str().map(str::to_string);
        self.note = p["note"].as_str().map(str::to_string);
        self.loaded = true;
    }
}

fn load_replies(t: usize, token: String) {
    let (id, epoch) = ST.with(|s| {
        let mut s = s.borrow_mut();
        if let Some(th) = s.threads.get_mut(t) {
            th.busy = true;
            th.failed = false;
        }
        (s.id.clone(), s.epoch)
    });
    render();
    zp::rt::spawn(async move {
        let res = zp::comments::comments_native(id, Some(token)).await;
        let _ = slint::invoke_from_event_loop(move || {
            ST.with(|s| {
                let mut s = s.borrow_mut();
                if s.epoch != epoch {
                    return;
                }
                let Some(th) = s.threads.get_mut(t) else {
                    return;
                };
                th.busy = false;
                match res {
                    Ok(p) => {
                        let got = p["comments"].as_array().cloned().unwrap_or_default();
                        th.replies
                            .get_or_insert_with(Vec::new)
                            .extend(got.into_iter().map(|c| Reply { c, open: false }));
                        th.next = p["next"].as_str().map(str::to_string);
                    }
                    Err(_) => th.failed = true,
                }
            });
            render();
        });
    });
}

fn render() {
    with_window(|w| {
        let duration = w.global::<Now>().get_duration() as f64;
        let px = (AVATAR * w.window().scale_factor()).round() as u32;
        let (rows, urls) = ST.with(|s| s.borrow().rows(duration));
        let missing: Vec<String> = ST.with(|s| {
            let mut s = s.borrow_mut();
            let want: Vec<String> = urls
                .iter()
                .filter(|u| !u.is_empty() && !s.avatars.contains_key(*u))
                .cloned()
                .collect();
            let new: Vec<String> = want
                .into_iter()
                .filter(|u| s.asked.insert(u.clone()))
                .collect();
            s.row_urls = urls;
            new
        });
        for url in missing {
            fetch_avatar(url, px);
        }
        ROWS.with(|m| sync(m, rows));
        let s = ST.with(|s| {
            let s = s.borrow();
            let state = if s.failed {
                1
            } else if s.loaded {
                2
            } else {
                0
            };
            let empty = s.loaded && s.threads.is_empty();
            let note = if empty {
                s.note.clone().unwrap_or_else(|| tr("commentsNone"))
            } else {
                String::new()
            };
            (state, note, s.count.clone(), s.sorts.len() > 1, s.sort)
        });
        let c = w.global::<Comments>();
        c.set_state(s.0);
        c.set_note(s.1.into());
        c.set_count(s.2.into());
        c.set_sortable(s.3);
        c.set_sort(s.4);
    });
}

impl St {
    /// Wiersze listy i adres awatara każdego z nich (pusty dla „Więcej odpowiedzi”).
    fn rows(&self, duration: f64) -> (Vec<ComRow>, Vec<String>) {
        let mut rows = Vec::new();
        let mut urls = Vec::new();
        for (t, th) in self.threads.iter().enumerate() {
            let label = if th.replies.is_some() {
                tr("commentsHide")
            } else if th.c["thread"].is_string() {
                if th.failed {
                    tr("retry")
                } else {
                    let n = th.c["replies"].as_str().unwrap_or("");
                    tr("commentsReplies").replace("{n}", n)
                }
            } else {
                String::new()
            };
            let gap = if t == 0 { 0.0 } else { 14.0 };
            rows.push(self.row(&th.c, th.open, t, -1, gap, label, th.busy, duration));
            urls.push(avatar_url(&th.c));
            let Some(replies) = &th.replies else {
                continue;
            };
            for (r, rep) in replies.iter().enumerate() {
                rows.push(self.row(
                    &rep.c,
                    rep.open,
                    t,
                    r as i32,
                    12.0,
                    String::new(),
                    false,
                    duration,
                ));
                urls.push(avatar_url(&rep.c));
            }
            if th.next.is_some() {
                let label = tr(if th.failed { "retry" } else { "commentsMore" });
                rows.push(ComRow {
                    kind: 1,
                    thread: t as i32,
                    reply: -1,
                    gap: 4.0,
                    replies: label.into(),
                    busy: th.busy,
                    ..ComRow::default()
                });
                urls.push(String::new());
            }
        }
        (rows, urls)
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        c: &Value,
        open: bool,
        t: usize,
        r: i32,
        gap: f32,
        replies: String,
        busy: bool,
        duration: f64,
    ) -> ComRow {
        let text = c["text"].as_str().unwrap_or("");
        let long = utf16_len(text) > LONG;
        let shown = if long && !open {
            clip(text, LONG)
        } else {
            text.to_string()
        };
        let likes = c["likes"].as_str().unwrap_or("");
        let avatar = self.avatars.get(&avatar_url(c)).cloned();
        ComRow {
            kind: 0,
            thread: t as i32,
            reply: r,
            gap,
            author: c["author"].as_str().unwrap_or("").into(),
            creator: c["byCreator"].as_bool().unwrap_or(false),
            when: c["when"].as_str().unwrap_or("").into(),
            pinned: c["pinned"].as_bool().unwrap_or(false),
            text: styled(&shown, duration),
            likes: if likes == "0" {
                "".into()
            } else {
                likes.into()
            },
            more: if long {
                tr(if open { "less" } else { "more" }).into()
            } else {
                "".into()
            },
            replies: replies.into(),
            busy,
            has_avatar: avatar.is_some(),
            avatar: avatar.unwrap_or_default(),
        }
    }
}

fn avatar_url(c: &Value) -> String {
    c["avatar"].as_str().unwrap_or("").to_string()
}

fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// Skraca do `n` jednostek UTF-16 z „…” na końcu; nie tnie znaku spoza BMP na pół.
fn clip(s: &str, n: usize) -> String {
    let mut used = 0;
    let end = s
        .char_indices()
        .find(|(_, c)| {
            used += c.len_utf16();
            used > n
        })
        .map_or(s.len(), |(i, _)| i);
    format!("{}…", s[..end].trim_end())
}

/// Treść z podziałem wierszy jako markdown StyledText: czas krótszy od utworu to link „t<sekundy>”.
pub fn styled(text: &str, duration: f64) -> StyledText {
    StyledText::from_markdown(&markdown(text, duration))
        .unwrap_or_else(|_| StyledText::from_plain_text(text))
}

fn markdown(text: &str, duration: f64) -> String {
    text.trim()
        .lines()
        .map(|l| {
            line(
                &l.split_whitespace().collect::<Vec<_>>().join(" "),
                duration,
            )
        })
        .collect::<Vec<_>>()
        // ukośnik na końcu wiersza to twarde złamanie, także pustego wiersza
        .join("\\\n")
}

/// Cały ciąg cyfr i dwukropków w postaci h:mm, m:ss albo h:mm:ss.
pub(crate) fn line(l: &str, duration: f64) -> String {
    let mut out = String::new();
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        if run.is_empty() {
            return;
        }
        match clock(run).filter(|&t| (t as f64) < duration) {
            Some(t) => out.push_str(&format!("[{}](t{t})", escape(run))),
            None => out.push_str(&escape(run)),
        }
        run.clear();
    };
    for ch in l.chars() {
        if ch.is_ascii_digit() || ch == ':' {
            run.push(ch);
        } else {
            flush(&mut run, &mut out);
            out.push_str(&escape(&ch.to_string()));
        }
    }
    flush(&mut run, &mut out);
    out
}

fn clock(s: &str) -> Option<u32> {
    let parts: Vec<&str> = s.split(':').collect();
    let ok = (2..=3).contains(&parts.len())
        && (1..=2).contains(&parts[0].len())
        && parts[1..].iter().all(|p| p.len() == 2)
        && parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit()));
    ok.then(|| {
        parts
            .iter()
            .fold(0, |sum, p| sum * 60 + p.parse::<u32>().unwrap_or(0))
    })
}

/// Każdy znak interpunkcji ASCII z ukośnikiem, żeby treść komentarza nie była składnią markdown ani HTML.
pub(crate) fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Podmienia tylko zmieniony środek listy, żeby doładowanie strony i rozwinięcie wątku nie tworzyły wierszy od nowa.
fn sync(m: &VecModel<ComRow>, new: Vec<ComRow>) {
    let old = m.row_count();
    let same = |i: usize, j: usize| m.row_data(i).as_ref() == Some(&new[j]);
    let p = (0..old.min(new.len())).take_while(|&i| same(i, i)).count();
    let q = (0..(old - p).min(new.len() - p))
        .take_while(|&k| same(old - 1 - k, new.len() - 1 - k))
        .count();
    for _ in p..old - q {
        m.remove(p);
    }
    for (k, row) in new[p..new.len() - q].iter().enumerate() {
        m.insert(p + k, row.clone());
    }
}

fn fetch_avatar(url: String, px: u32) {
    zp::rt::spawn(async move {
        let bytes = cover_cache::get(covers::cache_px(px), url.clone())
            .await
            .ok();
        let buf = match bytes {
            Some(b) => zp::rt::heavy(move || covers::fit(&b, px, px, 1.0))
                .await
                .ok()
                .flatten(),
            None => None,
        };
        let Some(buf) = buf else { return };
        let _ = slint::invoke_from_event_loop(move || {
            let img = Image::from_rgb8(buf);
            let rows: Vec<usize> = ST.with(|s| {
                let mut s = s.borrow_mut();
                s.avatars.insert(url.clone(), img.clone());
                (0..s.row_urls.len())
                    .filter(|&i| s.row_urls[i] == url)
                    .collect()
            });
            ROWS.with(|m| {
                for i in rows {
                    if let Some(mut r) = m.row_data(i) {
                        (r.avatar, r.has_avatar) = (img.clone(), true);
                        m.set_row_data(i, r);
                    }
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks_become_links_only_inside_the_track() {
        assert_eq!(
            line("czas 0:42 i 9:99", 120.0),
            "czas [0\\:42](t42) i 9\\:99"
        );
        assert_eq!(
            line("1:02:03 12:345 1:2", 4000.0),
            "[1\\:02\\:03](t3723) 12\\:345 1\\:2"
        );
    }

    #[test]
    fn markup_in_comments_stays_text_and_lines_stay_lines() {
        let md = markdown("  *nie* <b>gruby</b>\n\n# 1. linia  ", 0.0);
        assert_eq!(md, "\\*nie\\* \\<b\\>gruby\\<\\/b\\>\\\n\\\n\\# 1\\. linia");
        assert!(StyledText::from_markdown(&md).is_ok());
    }

    #[test]
    fn long_comments_clip_like_js_slice() {
        let s = format!("{}  reszta", "a".repeat(LONG - 1));
        assert_eq!(clip(&s, LONG), format!("{}…", "a".repeat(LONG - 1)));
        assert_eq!(utf16_len("😀"), 2);
    }
}
