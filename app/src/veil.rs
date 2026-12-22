use crate::ui::{AppWindow, Theme};
use slint::ComponentHandle;

pub mod time {
    pub const FADE: f64 = 0.16;
    pub const SLIDE: f64 = 0.28;
    pub const MELT: f64 = 0.5;
    pub const MENU: f64 = 0.09;
    pub const POP: f64 = 0.16;
    pub const LEAVE: f64 = 0.2;
    pub const PAGE_SHIFT: f32 = 20.0;
    pub const POP_SHIFT: f32 = 8.0;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Fade,
    Melt,
    Slide { from: (f32, f32), fade: bool },
    Push(f32),
    Hold,
    DrawerIn,
    DrawerOut,
}

fn page_kind(from: &str, to: &str, back: bool) -> Kind {
    if from != to && [from, to].into_iter().all(crate::shell::is_library) {
        return Kind::Fade;
    }
    let dir = if back { -1.0 } else { 1.0 };
    let shift = match (from, to) {
        ("player", _) => (0.0, -time::PAGE_SHIFT),
        (_, "player") => (0.0, time::PAGE_SHIFT),
        _ => (dir * time::PAGE_SHIFT, 0.0),
    };
    Kind::Slide { from: shift, fade: true }
}

pub fn moves(w: &AppWindow) -> bool {
    use i_slint_core::{window::WindowInner, MotionPreference};
    let t = w.global::<Theme>();
    let less = crate::sound::flag("zenith_reduce_motion", false);
    let on = t.get_skin() != "pixel" && !less;
    WindowInner::from_pub(w.window()).context().set_motion_preference(match less {
        true => MotionPreference::Reduced,
        false => MotionPreference::NoPreference,
    });
    t.set_still(!on);
    #[cfg(windows)]
    crate::layers::windows::set_still(!on);
    on
}

pub fn allowed(w: &AppWindow) -> bool {
    moves(w)
        && cfg!(windows)
        && w.global::<Theme>().get_glass() == 0.0
        && w.window().is_visible()
        && !w.window().is_minimized()
}

pub fn start(w: &AppWindow, area: [f32; 4], kind: Kind) {
    let on = allowed(w);
    w.global::<Theme>().set_veils(on);
    #[cfg(windows)]
    if on {
        if let Err(e) = layers::start(w, area, kind) {
            zenith_player_lib::diag::warn(format!("[app] transition: {e}"));
        }
    }
    #[cfg(not(windows))]
    let _ = (area, kind);
}

pub fn page(w: &AppWindow, from: &str, to: &str, back: bool) {
    let size = w.window().size().to_logical(w.window().scale_factor());
    let (x, y) = (w.get_sidebar_w(), w.global::<Theme>().get_titlebar_h());
    let on = allowed(w);
    let stage = crate::playerview::layout() == crate::playerview::CINEMA && (from == "player") != (to == "player");
    let area = match stage {
        true => [0.0, 0.0, size.width, size.height],
        false => [x, y, size.width - x - w.get_dock_w(), size.height - y - w.get_player_h()],
    };
    start(w, area, page_kind(from, to, back));
    w.global::<Theme>().set_entering(on);
}

pub fn sidebar(w: &AppWindow, from: f32) {
    let to = w.get_sidebar_w();
    let size = w.window().size().to_logical(w.window().scale_factor());
    let y = w.global::<Theme>().get_titlebar_h();
    let (rest, h) = (size.width - w.get_dock_w(), size.height - y - w.get_player_h());
    if w.global::<crate::ui::Nav>().get_tab() == "player" {
        return start(w, [0.0, y, rest, h], Kind::Fade);
    }
    let icons = if to > from { from - 18.0 } else { to };
    start(w, [0.0, y, icons, h], Kind::Fade);
    start(w, [to, y, rest - to, h], Kind::Push(from - to));
}

pub fn below(w: &AppWindow, [x, y, wd]: [f32; 3], dy: f32, fade: bool) {
    let size = w.window().size().to_logical(w.window().scale_factor());
    let y = y.max(w.global::<Theme>().get_titlebar_h());
    let h = size.height - y - w.get_player_h();
    if h > 0.0 && (fade || dy != 0.0) {
        start(w, [x, y, wd, h], Kind::Slide { from: (0.0, dy.clamp(-h, h)), fade });
    }
}

pub fn pop(w: &AppWindow, [x, y, wd, h]: [f32; 4], pad: f32, copied: bool) {
    start(w, [x - pad, y - pad, wd + 2.0 * pad, h + 2.0 * pad], Kind::Fade);
    if copied {
        start(w, [x, y, wd, h], Kind::Hold);
    }
}

pub fn drawer(w: &AppWindow, kind: Kind) -> bool {
    if !allowed(w) {
        return false;
    }
    let size = w.window().size().to_logical(w.window().scale_factor());
    let (head, bar) = (w.global::<Theme>().get_head_h(), w.get_player_h());
    let wide = (size.width * 0.92).min(380.0);
    let left = size.width - wide;
    start(w, [0.0, head, left, size.height - head], Kind::Fade);
    start(w, [left, size.height - bar, wide, bar], Kind::Fade);
    start(w, [left, head, wide, size.height - head - bar], kind);
    true
}

pub type Row = (i32, slint::SharedString, f32);

pub fn rows(w: &AppWindow, top: f32, old: &[Row], new: &[Row]) {
    let Some((y, by)) = shifted(old, new) else { return };
    let size = w.window().size().to_logical(w.window().scale_factor());
    let (x, head) = (w.get_sidebar_w(), w.global::<Theme>().get_titlebar_h());
    let y = (head + y - top).max(head);
    let area = [x, y, size.width - x - 12.0, size.height - y - w.get_player_h()];
    if area[3] > 0.0 && by.abs() < size.height && !w.global::<crate::ui::Queue>().get_open() {
        start(w, area, Kind::Slide { from: (0.0, by), fade: false });
    }
}

fn shifted(old: &[Row], new: &[Row]) -> Option<(f32, f32)> {
    let from = old.first()?.0.max(new.first()?.0);
    let part = |r: &'_ [Row]| r.partition_point(|r| r.0 < from);
    let (a, b) = (&old[part(old)..], &new[part(new)..]);
    let at = a.iter().zip(b).position(|(a, b)| a.1 != b.1)?;
    let (a, b) = (&a[at..], &b[at..]);
    let same = |a: &[Row], b: &[Row]| {
        let n = a.len().min(b.len());
        (n > 1 || n == 1 && a.len() == b.len()) && a.iter().zip(b).all(|(a, b)| a.1 == b.1)
    };
    (1..a.len().max(b.len())).find_map(|d| {
        if a.get(d..).is_some_and(|a| same(a, b)) {
            Some((a[0].2, a[d].2 - b[0].2))
        } else if b.get(d..).is_some_and(|b| same(a, b)) {
            Some((a[0].2, a[0].2 - b[d].2))
        } else {
            None
        }
    })
}

pub fn all(w: &AppWindow) {
    let size = w.window().size().to_logical(w.window().scale_factor());
    start(w, [0.0, 0.0, size.width, size.height], Kind::Fade);
}

pub fn install(w: &AppWindow) {
    let weak = w.as_weak();
    let last = std::cell::Cell::new(None);
    w.global::<crate::ui::Find>().on_placed(move |x, y, wd, h| {
        let Some(w) = weak.upgrade() else { return };
        let now = (h > 0.0).then_some([x, y, wd, h]);
        if let Some(area) = now.xor(last.replace(now)) {
            #[cfg(windows)]
            let copied = now.is_some() && crate::layers::windows::existing().is_some();
            #[cfg(not(windows))]
            let copied = false;
            pop(&w, area, 54.0, copied);
        }
    });
}

pub fn running() -> bool {
    #[cfg(windows)]
    return layers::running();
    #[cfg(not(windows))]
    false
}

#[cfg(windows)]
mod layers {
    use super::{time, Kind};
    use crate::layers::motion::{Ease, Step};
    use crate::layers::windows::{for_veil, Compositor, Node};
    use crate::ui::AppWindow;
    use slint::ComponentHandle;
    use std::cell::RefCell;
    use std::time::Duration;
    use windows::core::Result;
    use windows::Win32::Foundation::HWND;

    const MOST_PX: usize = 6_000_000;
    const DIM: f32 = 0.45;

    struct Veil {
        id: u32,
        owner: HWND,
        rect: [usize; 4],
        group: Node,
        nodes: Vec<Node>,
    }

    thread_local! {
        static V: RefCell<(u32, Vec<Veil>)> = const { RefCell::new((0, Vec::new())) };
    }

    pub fn running() -> bool {
        V.with(|v| !v.borrow().1.is_empty())
    }

    fn end(id: u32) {
        let gone = V.with(|v| {
            let v = &mut v.borrow_mut().1;
            v.iter().position(|x| x.id == id).map(|i| v.remove(i))
        });
        if let Some(Veil { owner, group, nodes, .. }) = gone {
            drop((nodes, group));
            let _ = for_veil(owner).and_then(|c| c.commit());
        }
    }

    pub fn start(w: &AppWindow, [x, y, wd, ht]: [f32; 4], kind: Kind) -> Result<()> {
        let Some(owner) = crate::chrome::hwnd_of(w) else { return Ok(()) };
        let k = w.window().scale_factor();
        let size = w.window().size();
        let px = |v: f32, most: u32| (v * k).round().clamp(0.0, most as f32) as usize;
        let rect = [px(x, size.width), px(y, size.height), px(x + wd, size.width), px(y + ht, size.height)];
        let rect @ [x0, y0, x1, y1] = crate::layers::flip_rect(w.window(), rect);
        if x1 <= x0 || y1 <= y0 || (x1 - x0) * (y1 - y0) > MOST_PX {
            return Ok(());
        }
        let comp = for_veil(owner)?;
        let group = comp.veil()?;
        let ahead = if let Kind::Push(by) = kind { (by.min(0.0) * k).round() } else { 0.0 };
        let ahead = if i_slint_core::mirrored() { -ahead } else { ahead };
        let from = x0 as f32 + ahead.min(0.0);
        comp.clip(&group, from, y0 as f32, (x1 - x0) as f32 + ahead.abs(), (y1 - y0) as f32)?;
        let old = comp.shot(owner, &group, rect)?;
        old.place(x0 as f32, y0 as f32)?;
        comp.commit()?;
        if kind == Kind::Melt {
            comp.wait()?;
        }
        let id = V.with(|v| {
            let v = &mut *v.borrow_mut();
            v.1.retain(|o| o.rect != rect);
            v.0 += 1;
            v.1.push(Veil { id: v.0, owner, rect, group, nodes: vec![old] });
            v.0
        });
        let weak = w.as_weak();
        i_slint_backend_winit::after_frame(owner.0 as isize, move || {
            slint::Timer::single_shot(Duration::ZERO, move || {
                if let Some(w) = weak.upgrade() {
                    w.global::<crate::ui::Theme>().set_entering(false);
                }
            });
            if let Err(e) = go(id, rect, kind, k) {
                zenith_player_lib::diag::warn(format!("[app] transition: {e}"));
                end(id);
            }
        });
        w.window().request_redraw();
        slint::Timer::single_shot(Duration::from_millis(1500), move || end(id));
        Ok(())
    }

    fn dark(comp: &Compositor, owner: HWND, parent: &Node, [x0, y0, x1, y1]: [usize; 4]) -> Result<Node> {
        const N: usize = 32;
        let mut tile = comp.layer(owner, Some(parent), &[0xff00_0000; N * N], N as i32, N as i32)?;
        let s = (x1 - x0).max(y1 - y0) as f32 / (N - 2) as f32;
        comp.scale_fixed(&mut tile, s)?;
        tile.place(x0 as f32 - s, y0 as f32 - s)?;
        Ok(tile)
    }

    fn go(id: u32, rect: [usize; 4], kind: Kind, k: f32) -> Result<()> {
        let secs = V.with(|v| -> Result<f64> {
            let v = &mut v.borrow_mut().1;
            let Some(v) = v.iter_mut().find(|x| x.id == id) else { return Ok(0.0) };
            let comp = for_veil(v.owner)?;
            let step = |secs: f64, from: f32, to: f32, ease: Ease| {
                comp.motion(&[Step { at: 0.0, secs, from, to, ease }])
            };
            let (soft, out) = (Ease::Css(0.25, 0.1, 0.25, 1.0), Ease::Css(0.16, 1.0, 0.3, 1.0));
            let right = |x: f32| if i_slint_core::mirrored() { -x } else { x };
            let (x0, wide) = (rect[0] as f32, (rect[2] - rect[0]) as f32);
            let secs = match kind {
                Kind::Hold => time::POP,
                Kind::DrawerIn => {
                    let under = comp.group_over(&v.group, &v.nodes[0])?;
                    let shade = dark(&comp, v.owner, &under, rect)?;
                    under.fade(&step(time::FADE, 0.0, DIM, soft)?)?;
                    let top = comp.group_over(&v.group, &under)?;
                    let new = comp.shot(v.owner, &top, rect)?;
                    new.place(x0, rect[1] as f32)?;
                    top.move_x(&step(time::SLIDE, right(wide), 0.0, out)?)?;
                    v.nodes.extend([shade, under, new, top]);
                    time::SLIDE
                }
                Kind::DrawerOut => {
                    let shade = dark(&comp, v.owner, &v.group, rect)?;
                    shade.fade(&step(time::FADE, DIM, 0.0, soft)?)?;
                    v.nodes[0].move_x(&step(time::LEAVE, x0, x0 + right(wide), out)?)?;
                    v.nodes.push(shade);
                    time::LEAVE
                }
                Kind::Fade | Kind::Melt => {
                    let secs = if kind == Kind::Fade { time::FADE } else { time::MELT };
                    v.group.fade(&step(secs, 1.0, 0.0, soft)?)?;
                    secs
                }
                Kind::Slide { .. } | Kind::Push(_) => {
                    let ((dx, dy), fade) = match kind {
                        Kind::Slide { from, fade } => (from, fade),
                        Kind::Push(by) => ((by, 0.0), false),
                        _ => return Ok(0.0),
                    };
                    let top = comp.group_over(&v.group, &v.nodes[0])?;
                    let new = comp.shot(v.owner, &top, rect)?;
                    new.place(x0, rect[1] as f32)?;
                    let dx = right(dx);
                    if dx != 0.0 {
                        top.move_x(&step(time::SLIDE, (dx * k).round(), 0.0, out)?)?;
                    }
                    if dy != 0.0 {
                        top.move_y(&step(time::SLIDE, (dy * k).round(), 0.0, out)?)?;
                    }
                    if fade {
                        top.fade(&step(time::FADE, 0.0, 1.0, soft)?)?;
                    }
                    v.nodes.extend([new, top]);
                    time::SLIDE
                }
            };
            comp.commit()?;
            Ok(secs)
        })?;
        slint::Timer::single_shot(Duration::from_secs_f64(secs + 0.02), move || end(id));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_come_from_the_side_they_are_on() {
        let from = |k: Kind| match k {
            Kind::Slide { from, fade: true } => from,
            k => panic!("{k:?}"),
        };
        assert!(from(page_kind("home", "explore", false)).0 > 0.0);
        assert!(from(page_kind("home", "explore", true)).0 < 0.0);
        assert!(from(page_kind("home", "player", true)).1 > 0.0, "odtwarzacz zawsze z dołu");
        assert!(from(page_kind("player", "home", true)).1 < 0.0);
        assert_eq!(page_kind("library", "library:albums", false), Kind::Fade);
        assert_eq!(page_kind("favorites", "library:collections:lib:3", true), Kind::Fade);
        assert!(from(page_kind("library:albums", "collection:VL1", false)).0 > 0.0);
    }

    #[test]
    fn rows_slide_only_when_one_run_left_or_came() {
        let list = |from: i32, ids: &str| -> Vec<Row> {
            let row = |(k, c): (usize, char)| (from + k as i32, c.to_string().into(), (from + k as i32) as f32 * 58.0);
            ids.chars().enumerate().map(row).collect()
        };
        let by = |a: &str, b: &str| shifted(&list(0, a), &list(0, b));
        assert_eq!(by("abcd", "acde"), Some((58.0, 58.0)), "usunięty b, z dołu dochodzi e");
        assert_eq!(by("abcde", "axybc"), Some((58.0, -116.0)), "dołożone x i y");
        assert_eq!(by("abcd", "axyb"), None, "jeden wspólny wiersz to za mało");
        assert_eq!(by("abc", "ac"), Some((58.0, 58.0)), "krótka lista");
        assert_eq!(by("abcd", "abcd"), None);
        assert_eq!(by("abcd", "dcba"), None, "sortowanie");
        assert_eq!(by("", "abc"), None);
        assert_eq!(shifted(&list(0, "abcdef"), &list(2, "cdefgh")), None, "przewinięcie");
    }
}
