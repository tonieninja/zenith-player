//! `zenith --po-token`: ukryta strona YouTube, która robi tokeny PO i podaje je silnikowi przez potok.
use std::io::{BufRead, Read, Write};
use zenith_player_lib::potoken::{Job, Reply, FLAG, LIFE};

// pusty odtwarzacz osadzony ma tego samego klienta WebPO co strona główna przy 1/3 jej pamięci
const PAGE: &str = "https://www.youtube.com/embed/";
const HOSTS: [&str; 7] = [
    "youtube.com",
    "google.com",
    "gstatic.com",
    "googleapis.com",
    "ytimg.com",
    "googlevideo.com",
    "doubleclick.net",
];

const SCRIPT: &str = r#"(() => {
  if (window.top !== window) return;
  document.addEventListener('play', (e) => {
    const m = e.target;
    if (m && typeof m.pause === 'function') { m.muted = true; m.pause(); }
  }, true);
  const say = (m) => window.ipc.postMessage(JSON.stringify(m));
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  // nazwy zmiennych zmieniają się z każdą wersją strony, metoda `wpc` zostaje
  const find = () => {
    for (const k of Object.getOwnPropertyNames(window)) {
      try {
        for (const v of Object.values(window[k])) {
          if (v && typeof v === 'object' && typeof v.wpc === 'function') return v.wpc;
        }
      } catch (e) { continue; }
    }
    return null;
  };
  const mint = async (wpc, c) => {
    for (let n = 0; n < 40; n++) {
      try {
        const t = await (await wpc()).mws({c, mc: false, me: false});
        if (typeof t === 'string' && t.length > 20) return t;
      } catch (e) {
        if (!String(e).includes('SDF:notready')) throw e;
      }
      await sleep(200);
    }
    throw new Error('webpo client not ready');
  };
  (async () => {
    let wpc = null;
    for (let n = 0; n < 60 && !wpc; n++) {
      wpc = find();
      if (!wpc) await sleep(200);
    }
    if (!wpc) return say({e: 'webpo client missing'});
    for (const [i, c] of IDS.entries()) {
      try { say({i, t: await mint(wpc, c)}); } catch (e) { say({i, e: String(e)}); }
    }
  })();
})();"#;

fn allowed(url: &str) -> bool {
    if url.starts_with("about:") {
        return true;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    HOSTS
        .iter()
        .any(|d| host == *d || host.strip_suffix(d).is_some_and(|h| h.ends_with('.')))
}

fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", line.replace('\n', " "));
    let _ = out.flush();
}

fn fail(why: String) -> ! {
    let r = Reply {
        e: Some(why),
        ..Default::default()
    };
    say(&serde_json::to_string(&r).unwrap_or_default());
    std::process::exit(1)
}

fn page<'a>(job: &Job, context: &'a mut wry::WebContext) -> wry::WebViewBuilder<'a> {
    let ids = serde_json::to_string(&job.ids).unwrap_or_default();
    let b = wry::WebViewBuilder::new_with_web_context(context)
        .with_url(PAGE)
        .with_user_agent(&job.user_agent)
        .with_initialization_script(SCRIPT.replace("IDS", &ids))
        .with_navigation_handler(|url| allowed(&url))
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_ipc_handler(|m| say(m.body()));
    crate::account::with_proxy(b, job.proxy.as_deref())
}

/// Druga rzecz w programie, zaraz po skryptach: ten proces nie dotyka profilu ani ustawień.
pub fn run_child() -> bool {
    if std::env::args().nth(1).as_deref() != Some(FLAG) {
        return false;
    }
    let mut line = String::new();
    let read = std::io::stdin().lock().read_line(&mut line);
    let Ok(job) = read.map_err(drop).and_then(|_| serde_json::from_str(&line).map_err(drop)) else {
        return true;
    };
    // silnik zamyka wejście, gdy ma tokeny albo gdy sam znika
    std::thread::spawn(|| {
        let _ = std::io::stdin().read(&mut [0]);
        std::process::exit(0)
    });
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(LIFE));
        fail("the page took too long".into())
    });
    let e = show(job).err().unwrap_or_default();
    fail(e)
}

#[cfg(not(target_os = "linux"))]
fn show(job: Job) -> Result<(), String> {
    use winit::application::ApplicationHandler;
    use winit::event::WindowEvent;
    use winit::event_loop::{ActiveEventLoop, EventLoop};
    use winit::window::{Window, WindowId};

    struct Host(Job, Option<(wry::WebView, wry::WebContext, Window)>);
    impl ApplicationHandler for Host {
        fn resumed(&mut self, on: &ActiveEventLoop) {
            if self.1.is_some() {
                return;
            }
            let hidden = Window::default_attributes().with_visible(false);
            let made = on.create_window(hidden).map_err(|e| e.to_string()).and_then(|w| {
                let mut context = wry::WebContext::new(Some(self.0.dir.clone()));
                let view = page(&self.0, &mut context).build(&w).map_err(|e| e.to_string())?;
                Ok((view, context, w))
            });
            match made {
                Ok(all) => self.1 = Some(all),
                Err(e) => fail(e),
            }
        }
        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }
    #[allow(unused_mut)]
    let mut events = EventLoop::builder();
    #[cfg(target_os = "macos")]
    {
        // bez ikony w Docku na te kilka sekund
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        events.with_activation_policy(ActivationPolicy::Prohibited);
    }
    let events = events.build().map_err(|e| e.to_string())?;
    events.run_app(&mut Host(job, None)).map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
fn show(job: Job) -> Result<(), String> {
    use wry::WebViewBuilderExtUnix;
    gtk::init().map_err(|e| e.to_string())?;
    let host = gtk::Window::new(gtk::WindowType::Toplevel);
    let mut context = wry::WebContext::new(Some(job.dir.clone()));
    let _view = page(&job, &mut context).build_gtk(&host).map_err(|e| e.to_string())?;
    gtk::main();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_stays_on_google_hosts() {
        assert!(allowed("https://www.youtube.com/embed/"));
        assert!(allowed("https://accounts.google.com?x=1"));
        assert!(allowed("about:blank"));
        assert!(!allowed("https://evil-youtube.com/"));
        assert!(!allowed("https://youtube.com.example.org/"));
        assert!(!allowed("https://youtube.com@example.org/"));
        assert!(!allowed("http://www.youtube.com/"));
        assert!(!allowed("file:///C:/x"));
    }
}
