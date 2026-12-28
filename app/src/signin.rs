//! `zenith --sign-in`: okno logowania Google w osobnym procesie, bo start WebView2 zajmuje wątek okna nawet na 10 s.
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{ChildStdin, Command, Stdio};
use std::time::Duration;
use zenith_player_lib as zp;

const FLAG: &str = "--sign-in";
// ciasteczka sesji dochodzą chwilę po załadowaniu strony YouTube
const CAPTURE_DELAY: Duration = Duration::from_millis(280);
const CAPTURE_AGAIN: Duration = Duration::from_secs(1);
const CAPTURE_TRIES: u32 = 10;

#[derive(Serialize, Deserialize)]
pub struct Job {
    pub dir: PathBuf,
    pub title: String,
    pub proxy: Option<String>,
}

/// Wiersz od okna logowania; `Closed` i `Failed` są ostatnie.
#[derive(Serialize, Deserialize)]
pub enum Said {
    Cookies(Vec<zp::RawCookie>),
    GaveUp,
    Closed,
    Failed(String),
}

/// Otwarte okno; upuszczone zamyka się razem z procesem.
pub struct Login(ChildStdin);

impl Login {
    pub fn front(&mut self) {
        let _ = self.0.write_all(b"front\n");
    }
}

pub fn launch(job: &Job, said: impl Fn(Said) + Send + 'static) -> Result<Login, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = Command::new(exe)
        .arg(FLAG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let (Some(mut to), Some(from)) = (child.stdin.take(), child.stdout.take()) else {
        return Err("no pipes".into());
    };
    let line = serde_json::to_string(job).map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let mut over = false;
        for line in BufReader::new(from).lines().map_while(Result::ok) {
            let Ok(m) = serde_json::from_str(&line) else { continue };
            over = matches!(m, Said::Closed | Said::Failed(_));
            said(m);
            if over {
                break;
            }
        }
        if !over {
            said(Said::Failed("the window is gone".into()));
        }
        let _ = child.wait();
    });
    writeln!(to, "{line}").map_err(|e| e.to_string())?;
    Ok(Login(to))
}

fn say(m: &Said) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", serde_json::to_string(m).unwrap_or_default());
    let _ = out.flush();
}

#[derive(Debug)]
enum Ev {
    #[cfg(not(target_os = "linux"))]
    Loaded,
    Front,
    Quit,
}

/// Zaraz po starcie programu: ten proces nie dotyka bazy ani ustawień.
pub fn run_child() -> bool {
    if std::env::args().nth(1).as_deref() != Some(FLAG) {
        return false;
    }
    let mut line = String::new();
    let read = std::io::stdin().lock().read_line(&mut line);
    let Ok(job) = read.map_err(drop).and_then(|_| serde_json::from_str(&line).map_err(drop)) else {
        return true;
    };
    #[cfg(windows)]
    zp::set_app_id(crate::engine::ID);
    if let Err(e) = show(job) {
        say(&Said::Failed(e));
    }
    true
}

fn listen(tell: impl Fn(Ev) + Send + 'static) {
    std::thread::spawn(move || {
        for _ in std::io::stdin().lock().lines().map_while(Result::ok) {
            tell(Ev::Front);
        }
        tell(Ev::Quit);
        // WebView2 w trakcie startu nie oddaje pętli, a główne okno już tego logowania nie chce
        std::thread::sleep(Duration::from_secs(3));
        std::process::exit(0)
    });
}

fn page<'a>(job: &Job, context: &'a mut wry::WebContext, loaded: impl Fn() + 'static) -> wry::WebViewBuilder<'a> {
    let b = wry::WebViewBuilder::new_with_web_context(context)
        .with_url(
            "https://accounts.google.com/ServiceLogin?service=youtube&passive=true\
             &continue=https%3A%2F%2Fmusic.youtube.com%2F",
        )
        .with_user_agent(zp::login_user_agent())
        .with_background_color((12, 14, 20, 255))
        .with_navigation_handler(|url| match zp::login_decide(&url) {
            zp::LoginNav::Allow => true,
            zp::LoginNav::OpenExternal => {
                let _ = open::that_detached(&url);
                false
            }
            zp::LoginNav::Block => false,
        })
        // „Pomoc” i podobne linki w nowej karcie idą do przeglądarki, a nie do okna bez paska adresu
        .with_new_window_req_handler(|url, _| {
            if zp::login_decide(&url) != zp::LoginNav::Block {
                let _ = open::that_detached(&url);
            }
            wry::NewWindowResponse::Deny
        })
        .with_download_started_handler(|_, _| false)
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, wry::PageLoadEvent::Finished) && zp::login_finished(&url) {
                loaded();
            }
        });
    // bez własnych argumentów wry wyłącza SmartScreen, a z nimi pomija proxy, więc idzie ono tędy
    #[cfg(windows)]
    let b = wry::WebViewBuilderExtWindows::with_additional_browser_args(b, browser_args(job.proxy.as_deref()));
    with_proxy(b, job.proxy.as_deref())
}

#[cfg(windows)]
fn browser_args(proxy: Option<&str>) -> String {
    match proxy.and_then(proxy_config) {
        Some(wry::ProxyConfig::Http(e)) => format!("--proxy-server=http://{}:{}", e.host, e.port),
        Some(wry::ProxyConfig::Socks5(e)) => format!("--proxy-server=socks5://{}:{}", e.host, e.port),
        None => String::new(),
    }
}

// macOS przyjmuje proxy w WebView dopiero od wersji 14, więc tam działa proxy systemu (proxy::through)
pub fn with_proxy<'a>(b: wry::WebViewBuilder<'a>, url: Option<&str>) -> wry::WebViewBuilder<'a> {
    match url.and_then(proxy_config) {
        Some(cfg) if !cfg!(target_os = "macos") => b.with_proxy_config(cfg),
        _ => b,
    }
}

fn proxy_config(url: &str) -> Option<wry::ProxyConfig> {
    let (scheme, rest) = url.split_once("://")?;
    let hostport = rest.rsplit('@').next()?.trim_end_matches('/');
    let (host, port) = hostport.rsplit_once(':')?;
    let end = wry::ProxyEndpoint {
        host: host.to_string(),
        port: port.to_string(),
    };
    match scheme {
        "http" | "https" => Some(wry::ProxyConfig::Http(end)),
        s if s.starts_with("socks5") => Some(wry::ProxyConfig::Socks5(end)),
        _ => None,
    }
}

/// Próba numer `n`; mówi, po jakim czasie następna.
fn capture(view: &wry::WebView, n: u32) -> Option<Duration> {
    let got = view.cookies().unwrap_or_default().into_iter().map(|c| zp::RawCookie {
        name: c.name().to_string(),
        value: c.value().to_string(),
        host: c.domain().unwrap_or_default().to_string(),
        path: c.path().unwrap_or("/").to_string(),
        secure: c.secure().unwrap_or(false),
        http_only: c.http_only().unwrap_or(false),
    });
    say(&Said::Cookies(got.collect()));
    if n + 1 < CAPTURE_TRIES {
        return Some(CAPTURE_AGAIN);
    }
    say(&Said::GaveUp);
    None
}

#[cfg(not(target_os = "linux"))]
fn show(job: Job) -> Result<(), String> {
    use std::time::Instant;
    use winit::application::ApplicationHandler;
    use winit::dpi::LogicalSize;
    use winit::event::WindowEvent;
    use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
    use winit::window::{Window, WindowId};

    struct Host {
        job: Job,
        tell: EventLoopProxy<Ev>,
        made: Option<(wry::WebView, wry::WebContext, Window)>,
        next: Option<(Instant, u32)>,
        failed: Option<String>,
    }
    impl ApplicationHandler<Ev> for Host {
        fn resumed(&mut self, on: &ActiveEventLoop) {
            if self.made.is_some() {
                return;
            }
            let look = Window::default_attributes()
                .with_title(&self.job.title)
                .with_inner_size(LogicalSize::new(500, 700))
                .with_min_inner_size(LogicalSize::new(360, 480))
                .with_visible(false);
            let made = on.create_window(look).map_err(|e| e.to_string()).and_then(|w| {
                let mut context = wry::WebContext::new(Some(self.job.dir.clone()));
                let tell = self.tell.clone();
                let loaded = move || drop(tell.send_event(Ev::Loaded));
                let view = page(&self.job, &mut context, loaded).build(&w).map_err(|e| e.to_string())?;
                w.set_visible(true);
                let _ = view.focus();
                Ok((view, context, w))
            });
            match made {
                Ok(all) => self.made = Some(all),
                Err(e) => {
                    self.failed = Some(e);
                    on.exit();
                }
            }
        }
        fn window_event(&mut self, on: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
            if matches!(e, WindowEvent::CloseRequested) {
                say(&Said::Closed);
                on.exit();
            }
        }
        fn user_event(&mut self, on: &ActiveEventLoop, e: Ev) {
            match e {
                Ev::Loaded => self.next = Some((Instant::now() + CAPTURE_DELAY, 0)),
                Ev::Front => {
                    if let Some((view, _, w)) = &self.made {
                        w.set_minimized(false);
                        w.focus_window();
                        let _ = view.focus();
                    }
                }
                Ev::Quit => on.exit(),
            }
        }
        fn about_to_wait(&mut self, on: &ActiveEventLoop) {
            if let (Some((at, n)), Some((view, ..))) = (self.next, &self.made) {
                if at <= Instant::now() {
                    self.next = capture(view, n).map(|d| (Instant::now() + d, n + 1));
                }
            }
            on.set_control_flow(self.next.map_or(ControlFlow::Wait, |(at, _)| ControlFlow::WaitUntil(at)));
        }
    }
    let mut events = EventLoop::with_user_event();
    #[cfg(target_os = "macos")]
    {
        // drugi proces nie dostaje drugiej ikony w Docku
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        events.with_activation_policy(ActivationPolicy::Accessory);
    }
    let events = events.build().map_err(|e| e.to_string())?;
    let (tell, front) = (events.create_proxy(), events.create_proxy());
    listen(move |e| drop(front.send_event(e)));
    let mut host = Host { job, tell, made: None, next: None, failed: None };
    events.run_app(&mut host).map_err(|e| e.to_string())?;
    host.failed.map_or(Ok(()), Err)
}

#[cfg(target_os = "linux")]
fn show(job: Job) -> Result<(), String> {
    use gtk::glib;
    use gtk::prelude::*;
    use std::cell::{Cell, RefCell};
    use wry::WebViewBuilderExtUnix;

    thread_local! {
        static VIEW: RefCell<Option<(wry::WebView, gtk::Window)>> = const { RefCell::new(None) };
        // kolejne załadowanie strony zaczyna próby od nowa
        static ROUND: Cell<u32> = const { Cell::new(0) };
    }
    fn later(wait: Duration, round: u32, n: u32) {
        glib::timeout_add_local_once(wait, move || {
            if ROUND.get() != round {
                return;
            }
            let next = VIEW.with(|v| v.borrow().as_ref().and_then(|(view, _)| capture(view, n)));
            if let Some(wait) = next {
                later(wait, round, n + 1);
            }
        });
    }

    gtk::init().map_err(|e| e.to_string())?;
    let host = gtk::Window::new(gtk::WindowType::Toplevel);
    host.set_title(&job.title);
    host.set_default_size(500, 700);
    host.set_position(gtk::WindowPosition::Center);
    host.connect_delete_event(|_, _| {
        say(&Said::Closed);
        gtk::main_quit();
        glib::Propagation::Stop
    });
    let mut context = wry::WebContext::new(Some(job.dir.clone()));
    let loaded = || {
        ROUND.set(ROUND.get() + 1);
        later(CAPTURE_DELAY, ROUND.get(), 0);
    };
    let view = page(&job, &mut context, loaded).build_gtk(&host).map_err(|e| e.to_string())?;
    host.show_all();
    VIEW.with(|v| *v.borrow_mut() = Some((view, host)));
    listen(|e| {
        glib::idle_add_once(move || match e {
            Ev::Front => VIEW.with(|v| {
                if let Some((_, host)) = v.borrow().as_ref() {
                    host.present();
                }
            }),
            Ev::Quit => gtk::main_quit(),
        });
    });
    gtk::main();
    drop(VIEW.take());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_dies_gives_the_sign_in_back() {
        let (tx, rx) = std::sync::mpsc::channel();
        let job = Job { dir: PathBuf::new(), title: String::new(), proxy: None };
        // plik testów nie zna tej flagi, więc kończy się od razu bez słowa
        let _login = launch(&job, move |m| drop(tx.send(m)));
        assert!(matches!(rx.recv_timeout(Duration::from_secs(20)), Ok(Said::Failed(_))));
    }

    #[test]
    fn proxy_urls_become_wry_endpoints() {
        let http = super::proxy_config("http://user:pw@10.0.0.1:8080/").unwrap();
        assert!(matches!(http, wry::ProxyConfig::Http(e) if e.host == "10.0.0.1" && e.port == "8080"));
        let socks = super::proxy_config("socks5h://proxy.lan:1080").unwrap();
        assert!(matches!(socks, wry::ProxyConfig::Socks5(e) if e.host == "proxy.lan"));
        assert!(super::proxy_config("ftp://x:1").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn the_login_window_keeps_smartscreen_and_the_proxy() {
        let args = super::browser_args(Some("http://127.0.0.1:18999"));
        assert_eq!(args, "--proxy-server=http://127.0.0.1:18999");
        assert_eq!(super::browser_args(None), "");
    }
}
