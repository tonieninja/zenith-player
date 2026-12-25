// Statystyki dla dociekliwych: co sekundę z silnika, póki panel otwarty i okno widać.
use crate::ui::{AppWindow, Nerd, NerdRow};
use serde_json::Value;
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use std::time::Duration;
use zenith_player_lib::{self as zp};

const DASH: &str = "—";

thread_local! {
    static TICK: Timer = Timer::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn khz(hz: f64) -> String {
    format!("{:.1} kHz", hz / 1000.0)
}

/// Pola silnika są tylko przy grającej talii; bez niej zostaje źródło, klient i itag.
pub fn rows(s: &Value) -> Vec<(String, String)> {
    let text = |k: &str| s[k].as_str().filter(|v| !v.is_empty()).unwrap_or(DASH).to_string();
    let source = match s["source"].as_str() {
        Some("stream") => tr("nerdSourceStream"),
        Some("local") => tr("nerdSourceLocal"),
        Some("saved") => tr("dlSaved"),
        Some("server") => tr("ownServer"),
        Some("spotify") => "Spotify".into(),
        _ => DASH.into(),
    };
    let mut rows = vec![(tr("nerdSource"), source), (tr("nerdClient"), text("client")), ("itag".into(), text("itag"))];
    rows.extend(s["refusals"].as_str().map(|n| (tr("nerdRefusals"), n.to_string())));
    let Some(out) = s["outputRate"].as_f64() else {
        return rows;
    };
    let codec: Vec<&str> = [s["codec"].as_str(), s["mime"].as_str()].into_iter().flatten().filter(|v| !v.is_empty()).collect();
    let sr = s["sampleRate"].as_f64().filter(|v| *v > 0.0);
    let mode = tr(if s["exclusive"].as_bool() == Some(true) { "nerdExclusive" } else { "nerdShared" });
    let output = match s["outputBits"].as_u64().filter(|b| *b > 0) {
        Some(b) => {
            let key = if s["outputFloat"].as_bool() == Some(true) { "nerdBitsFloat" } else { "nerdBits" };
            format!("{mode} · {}", tr(key).replace("{n}", &b.to_string()))
        }
        None => mode,
    };
    let num = |k: &str| s[k].as_f64().filter(|v| *v > 0.0);
    let mut buffer = format!("{:.1} s", s["bufferedSecs"].as_f64().unwrap_or(0.0));
    if let Some(p) = s["downloadedPct"].as_f64() {
        buffer += &format!(" · {}%", p.round());
    }
    rows.extend([
        (tr("nerdCodec"), if codec.is_empty() { DASH.into() } else { codec.join(" · ") }),
        (tr("nerdBitrate"), num("bitrateKbps").map_or(DASH.into(), |b| format!("{b} kb/s"))),
        (
            tr("nerdSampleRate"),
            match sr {
                None => DASH.into(),
                Some(sr) if sr == out => khz(sr),
                Some(sr) => format!("{} → {}", khz(sr), khz(out)),
            },
        ),
        (tr("nerdOutput"), output),
        (
            tr("nerdBitPerfect"),
            match s["notBitPerfect"].as_str() {
                None => tr("nerdYes"),
                Some("Loading") => DASH.into(),
                Some(why) => format!("{}: {}", tr("nerdNo"), tr(&format!("nerdWhy{why}"))),
            },
        ),
        (tr("nerdChannels"), num("channels").map_or(DASH.into(), |c| c.to_string())),
        (tr("nerdBuffer"), buffer),
        (tr("nerdLatency"), num("latencyMs").map_or(DASH.into(), |l| format!("{} ms", l.round()))),
        (tr("nerdUnderruns"), s["underruns"].as_u64().unwrap_or(0).to_string()),
    ]);
    rows
}

/// Pobrany utwór z YouTube leży pod tym samym adresem co plik użytkownika, różni je tylko id.
fn saved(src: &str) -> bool {
    src.contains("/offline/") && src.rsplit('/').next().is_some_and(|id| !zp::is_local_id(id))
}

fn show(w: &AppWindow) {
    // okno w zasobniku albo zminimalizowane nie musi pytać silnika
    if !crate::engine::visible() {
        return;
    }
    let mut stats = zp::diag::nerd_stats_now();
    if stats["source"] == "local" && saved(&zp::native_audio::active_src()) {
        stats["source"] = "saved".into();
    }
    let got = rows(&stats);
    let model: Vec<NerdRow> = got.into_iter().map(|(k, v)| NerdRow { k: k.into(), v: v.into() }).collect();
    // te same wartości co sekundę nie przebudowują panelu ani jego kopii nad warstwami
    if !w.global::<Nerd>().get_rows().iter().eq(model.iter().cloned()) {
        w.global::<Nerd>().set_rows(ModelRc::new(VecModel::from(model)));
    }
    #[cfg(windows)]
    lift(w);
}

#[cfg(windows)]
fn lift(w: &AppWindow) {
    use crate::ui::Theme;
    let nerd = w.global::<Nerd>();
    let k = w.window().scale_factor();
    let width = w.window().size().width as f32;
    let px = |v: f32| (v * k).round().max(0.0) as usize;
    let top = w.global::<Theme>().get_head_h() + 12.0;
    let right = width - px(16.0) as f32;
    let rect = [(right - 300.0 * k).max(0.0) as usize, px(top), right as usize, px(top + nerd.get_h())];
    let rect = crate::layers::flip_rect(w.window(), rect);
    copy::sync(w, 5, nerd.get_open().then_some(rect), 12.0 * w.global::<Theme>().get_round() * k);
}

/// Shift+I: panel wł./wył.
pub fn toggle(w: &AppWindow) {
    let open = !w.global::<Nerd>().get_open();
    w.global::<Nerd>().set_open(open);
    if !open {
        TICK.with(Timer::stop);
        #[cfg(windows)]
        lift(w);
        return;
    }
    show(w);
    let weak = w.as_weak();
    TICK.with(|t| {
        t.start(TimerMode::Repeated, Duration::from_secs(1), move || {
            if let Some(w) = weak.upgrade() {
                show(&w);
            }
        })
    });
}

pub fn install(w: &AppWindow) {
    #[cfg(windows)]
    {
        // `pad` to zasięg cienia; 0 = karta powitania, która wchodzi razem ze swoją stroną
        let placed = |id: u32, radius: f32, pad: f32| {
            let weak = w.as_weak();
            let last = std::cell::Cell::new(None);
            move |x: f32, y: f32, wd: f32, h: f32| {
                let Some(w) = weak.upgrade() else { return };
                let now = (wd > 0.0).then_some([x, y, wd, h]);
                let was = last.replace(now);
                if let Some(area) = now.xor(was).filter(|_| pad > 0.0) {
                    let copied = now.is_some() && crate::layers::windows::existing().is_some();
                    crate::veil::pop(&w, area, pad, copied);
                }
                let k = w.window().scale_factor();
                let px = |v: f32| (v * k).round().max(0.0) as usize;
                let rect = (wd > 0.0)
                    .then(|| crate::layers::flip_rect(w.window(), [px(x), px(y), px(x + wd), px(y + h)]));
                copy::sync(&w, id, rect, radius * w.global::<crate::ui::Theme>().get_round() * k);
            }
        };
        w.global::<crate::ui::Tips>().on_placed(placed(7, 8.0, 16.0));
        w.global::<crate::ui::Fx>().on_placed(placed(8, 16.0, 60.0));
        w.global::<crate::ui::Onb>().on_placed(placed(9, 24.0, 0.0));
    }
    let weak = w.as_weak();
    w.global::<Nerd>().on_close(move || {
        if let Some(w) = weak.upgrade().filter(|w| w.global::<Nerd>().get_open()) {
            toggle(&w);
        }
    });
}

/// Po klatce okna: nowe piksele panelu nad warstwami.
pub fn frame() {
    #[cfg(windows)]
    copy::frame();
}

// Szyna tekstu i teledysk leżą nad oknem, więc panel i lista podpowiedzi wracają nad nie jako kopia swoich pikseli.
#[cfg(windows)]
pub(crate) mod copy {
    use crate::layers::motion::{Ease, Step};
    use crate::layers::windows::{existing, shared, Node};
    use crate::ui::AppWindow;
    use crate::veil::time;
    use slint::ComponentHandle;
    use std::cell::RefCell;

    // 1 menu, 2 toasty, 3–4 tryb kinowy, 5 ten panel, 6 lista podpowiedzi, 7 dymek, 8 panel efektów, 9 karta powitania
    struct Copy {
        id: u32,
        owner: windows::Win32::Foundation::HWND,
        group: Node,
        rect: [usize; 4],
        body: Option<(Node, usize, usize)>,
        radius: f32,
        // przesunięcie (px), z którego nowa kopia wchodzi z przenikaniem; None pokazuje ją od razu
        from: Option<f32>,
    }

    thread_local! {
        static C: RefCell<Vec<Copy>> = const { RefCell::new(Vec::new()) };
    }

    /// Prostokąt okna w px fizycznych kopiowany nad warstwy pod numerem `id`; None zdejmuje kopię.
    pub fn sync(w: &AppWindow, id: u32, rect: Option<[usize; 4]>, radius: f32) {
        let owner = crate::chrome::hwnd_of(w).filter(|_| existing().is_some());
        let (Some(owner), Some(rect)) = (owner, rect) else {
            let had = C.with(|c| {
                let mut c = c.borrow_mut();
                let n = c.len();
                c.retain(|x| x.id != id);
                c.len() != n
            });
            if had {
                if let Some(h) = crate::chrome::hwnd_of(w) {
                    i_slint_backend_winit::mirror(id, h.0 as isize, None);
                }
                existing().map(|c| c.commit());
            }
            return;
        };
        let res = C.with(|c| -> windows::core::Result<()> {
            let mut c = c.borrow_mut();
            if c.iter().any(|x| x.id == id && x.rect == rect && x.radius == radius) {
                return Ok(());
            }
            let (group, from) = match c.iter().position(|x| x.id == id) {
                Some(i) => {
                    let was = c.remove(i);
                    (was.group, was.from)
                }
                // lista szukania, dymek i panel efektów wchodzą, reszta nadąża za klawiaturą
                None => {
                    let from = match id {
                        6 | 7 => Some(0.0),
                        8 => Some((time::POP_SHIFT * w.window().scale_factor()).round()),
                        _ => None,
                    };
                    (shared(owner)?.overlay()?, from.filter(|_| crate::veil::allowed(w)))
                }
            };
            i_slint_backend_winit::mirror(id, owner.0 as isize, Some(rect));
            c.push(Copy { id, owner, group, rect, body: None, radius, from });
            w.window().request_redraw();
            Ok(())
        });
        if let Err(e) = res {
            zenith_player_lib::diag::warn(format!("[app] copy over layers: {e}"));
        }
    }

    /// Pod oknem dialogowym szyna tekstu i teledysk gasną; po zamknięciu wracają, przy otwartej kolejce przyciemnione.
    pub fn under_modal(w: &AppWindow, on: bool) {
        crate::layers::windows::set_behind(on);
        let Some(comp) = existing() else { return };
        let drawer = w.global::<crate::ui::Queue>().get_open() && w.get_dock_w() == 0.0;
        let rest = if drawer { 0.55 } else { 1.0 };
        let (from, to) = if on { (rest, 0.0) } else { (0.0, rest) };
        let step = Step { at: 0.0, secs: 0.2, from, to, ease: Ease::Css(0.25, 0.1, 0.25, 1.0) };
        let res = comp.motion(&[step]).and_then(|a| comp.fade_content(&a)).and_then(|_| comp.commit());
        if let Err(e) = res {
            zenith_player_lib::diag::warn(format!("[app] layers under the window: {e}"));
        }
    }

    pub fn frame() {
        C.with(|c| {
            for x in c.borrow_mut().iter_mut() {
                let Some((mut px, rw, rh)) = i_slint_backend_winit::mirror_take(x.id) else { continue };
                let Ok(comp) = shared(x.owner) else { continue };
                crate::menu::round_corners(&mut px, rw, rh, x.radius);
                let res = match &x.body {
                    Some((node, w, h)) if (*w, *h) == (rw, rh) => node.update(&px, rw as i32, rh as i32),
                    _ => comp.layer(x.owner, Some(&x.group), &px, rw as i32, rh as i32).and_then(|node| {
                        node.place(x.rect[0] as f32, x.rect[1] as f32)?;
                        x.body = Some((node, rw, rh));
                        let Some(from) = x.from.take() else { return Ok(()) };
                        let ride = |from: f32, to: f32| {
                            let ease = Ease::Css(0.16, 1.0, 0.3, 1.0);
                            comp.motion(&[Step { at: 0.0, secs: time::POP, from, to, ease }])
                        };
                        x.group.fade(&ride(0.0, 1.0)?)?;
                        x.group.move_y(&ride(from, 0.0)?)
                    }),
                };
                if let Err(e) = res.and_then(|_| comp.commit()) {
                    zenith_player_lib::diag::warn(format!("[app] copy over layers: {e}"));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn stats_rows_follow_nerd_rows_from_the_web() {
        // bez grającej talii: same pola adresu
        let web = super::rows(&json!({ "source": "stream", "client": "WEB_REMIX", "itag": "251", "refusals": "429: 1" }));
        assert_eq!((web.len(), web[3].1.as_str()), (4, "429: 1"));
        assert_eq!(web[2], ("itag".into(), "251".into()));
        let s = json!({
            "source": "local", "outputRate": 48000.0, "sampleRate": 44100.0, "codec": "opus", "mime": "audio/webm",
            "bitrateKbps": 160, "channels": 2, "bufferedSecs": 1.25, "downloadedPct": 42.4, "latencyMs": 0, "underruns": 3
        });
        let r = super::rows(&s);
        assert_eq!(r.len(), 12);
        assert_eq!(r[1].1, "—");
        assert_eq!(r[3].1, "opus · audio/webm");
        assert_eq!(r[5].1, "44.1 kHz → 48.0 kHz");
        assert_eq!(r[9].1, "1.2 s · 42%");
        assert_eq!(r[10].1, "—");
        assert_eq!(r[11].1, "3");
    }
}
