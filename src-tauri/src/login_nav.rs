#[derive(Debug, PartialEq, Eq)]
pub enum NavDecision {
    Allow,
    OpenExternal,
    Block,
}

// z https://www.google.com/supported_domains: reguła „dwie litery po google.co” wpuszczała cudze domeny
const GOOGLE_COUNTRY: &str = concat!(
    "ad ae com.af com.ag al am co.ao com.ar as at com.au az ba com.bd be bf bg com.bh bi bj ",
    "com.bn com.bo com.br bs bt co.bw by com.bz ca cd cf cg ch ci co.ck cl cm cn com.co co.cr ",
    "com.cu cv com.cy cz de dj dk dm com.do dz com.ec ee com.eg es com.et fi com.fj fm fr ga ge ",
    "gg com.gh com.gi gl gm gr com.gt gy com.hk hn hr ht hu co.id ie co.il im co.in iq is it je ",
    "com.jm jo co.jp co.ke com.kh ki kg co.kr com.kw kz la com.lb li lk co.ls lt lu lv com.ly ",
    "co.ma md me mg mk ml com.mm mn com.mt mu mv mw com.mx com.my co.mz com.na com.ng com.ni ne ",
    "nl no com.np nr nu co.nz com.om com.pa com.pe com.pg com.ph com.pk pl pn com.pr ps pt com.py ",
    "com.qa ro ru rw com.sa com.sb sc se com.sg sh si sk com.sl sn so sm sr st com.sv td tg co.th ",
    "com.tj tl tm tn to com.tr tt com.tw co.tz com.ua co.ug co.uk com.uy co.uz com.vc co.ve co.vi ",
    "com.vn vu ws rs co.za co.zm co.zw cat",
);

fn is_google_country_host(h: &str) -> bool {
    GOOGLE_COUNTRY.split(' ').any(|cc| {
        h.strip_suffix(cc)
            .and_then(|r| r.strip_suffix("google."))
            .is_some_and(|r| r.is_empty() || r.ends_with('.'))
    })
}

pub fn host_allowed(host: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    const ROOTS: &[&str] = &[
        "google.com",
        "youtube.com",
        "youtube-nocookie.com",
        "ytimg.com",
        "gstatic.com",
        "recaptcha.net",
        "gvt1.com",
        "gvt2.com",
        "ggpht.com",
    ];
    ROOTS
        .iter()
        .any(|r| h == *r || h.ends_with(&format!(".{r}")))
        || is_google_country_host(&h)
}

// hosty Google z cudzą treścią lub reklamami: okno bez paska adresu pokazałoby tam fałszywą stronę logowania;
// blokada zamiast przeglądarki, bo na macOS i Linuksie tędy idą też ramki reklam
fn hosts_user_content(host: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    const HOSTS: &[&str] = &[
        "googleusercontent.com",
        "googleapis.com",
        "googlesyndication.com",
        "googletagmanager.com",
        "google-analytics.com",
        "doubleclick.net",
        "withgoogle.com",
        "sites.google.com",
        "docs.google.com",
        "drive.google.com",
        "script.google.com",
    ];
    HOSTS
        .iter()
        .any(|r| h == *r || h.ends_with(&format!(".{r}")))
}

pub fn decide(url: &url::Url) -> NavDecision {
    match url.scheme() {
        "about" | "data" | "blob" | "javascript" => NavDecision::Allow,
        "http" | "https" => match url.host_str() {
            Some(h) if hosts_user_content(h) => NavDecision::Block,
            // strona po zwykłym http mogła zostać podmieniona w sieci, a wyglądałaby jak logowanie Google
            Some(h) if host_allowed(h) && url.scheme() == "https" => NavDecision::Allow,
            Some(h) if host_allowed(h) => NavDecision::Block,
            Some(_) => NavDecision::OpenExternal,
            None => NavDecision::Block,
        },
        "mailto" | "tel" => NavDecision::OpenExternal,
        _ => NavDecision::Block,
    }
}

/// decide dla adresu jako tekstu (okno natywne); adres, którego nie da się odczytać, jest blokowany.
pub fn decide_str(url: &str) -> NavDecision {
    url::Url::parse(url).map_or(NavDecision::Block, |u| decide(&u))
}

pub fn is_finish_str(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| is_finish_page(&u))
}

pub fn is_finish_page(url: &url::Url) -> bool {
    if url.scheme() != "https" {
        return false;
    }
    let Some(h) = url.host_str() else {
        return false;
    };
    let h = h.to_ascii_lowercase();
    matches!(
        h.as_str(),
        "music.youtube.com" | "www.youtube.com" | "youtube.com" | "m.youtube.com"
    )
}

pub fn user_agent() -> &'static str {
    #[cfg(windows)]
    {
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36 Edg/141.0.0.0"
    }
    #[cfg(not(windows))]
    {
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.6 Safari/605.1.15"
    }
}

pub const LOADING_PAGE: &str = "login-loading.html";

// tylko własna strona aplikacji: inny port localhost to cudzy serwer w oknie logowania bez paska adresu
pub fn is_loading_page(url: &url::Url) -> bool {
    let at = (url.scheme(), url.host_str(), url.port());
    let dev = cfg!(debug_assertions) && at == ("http", Some("localhost"), Some(1420));
    url.path().strip_prefix('/') == Some(LOADING_PAGE)
        && (dev
            || matches!(
                at,
                ("tauri", Some("localhost"), None)
                    | ("http" | "https", Some("tauri.localhost"), None)
            ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> url::Url {
        url::Url::parse(s).unwrap()
    }

    #[test]
    fn google_flow_is_allowed() {
        for s in [
            "https://accounts.google.com/v3/signin/identifier",
            "https://accounts.google.com/v3/signin/challenge/pwd",
            "https://accounts.youtube.com/accounts/CheckConnection",
            "https://www.google.pl/accounts/SetSID",
            "https://accounts.google.co.uk/x",
            "https://www.google.com.br/x",
            "https://ssl.gstatic.com/x.js",
            "https://www.recaptcha.net/recaptcha/api2/anchor",
            "https://consent.youtube.com/m",
            "https://music.youtube.com/",
        ] {
            assert_eq!(decide(&u(s)), NavDecision::Allow, "{s}");
        }
    }

    #[test]
    fn iframe_schemes_do_not_hang() {
        assert_eq!(decide(&u("about:blank")), NavDecision::Allow);
        assert_eq!(decide(&u("about:srcdoc")), NavDecision::Allow);
        assert_eq!(decide(&u("data:text/html,x")), NavDecision::Allow);
        assert_eq!(
            decide(&u("blob:https://accounts.google.com/123")),
            NavDecision::Allow
        );
    }

    #[test]
    fn outside_links_go_to_browser() {
        assert_eq!(
            decide(&u("https://example.com/")),
            NavDecision::OpenExternal
        );
        assert_eq!(
            decide(&u("https://google.evil.com/")),
            NavDecision::OpenExternal
        );
        assert_eq!(
            decide(&u("https://notgoogle.com/")),
            NavDecision::OpenExternal
        );
        assert_eq!(decide(&u("file:///etc/passwd")), NavDecision::Block);
        assert_eq!(decide(&u("tauri://localhost/")), NavDecision::Block);
        assert_eq!(
            decide(&u("https://storage.googleapis.com/bucket/x.html")),
            NavDecision::Block
        );
        assert_eq!(
            decide(&u("https://bucket.storage.googleapis.com/x.html")),
            NavDecision::Block
        );
        assert_eq!(
            decide(&u("https://sites.google.com/view/x")),
            NavDecision::Block
        );
        for s in [
            "https://n-abc123-0lu-script.googleusercontent.com/userCodeAppPanel",
            "https://1.2.3.4.bc.googleusercontent.com/",
            "https://firebasestorage.googleapis.com/v0/b/x/o/a.html",
            "https://tpc.googlesyndication.com/sadbundle/x.html",
            "https://script.google.com/macros/s/x/exec",
            "http://accounts.google.com/signin",
        ] {
            assert_eq!(decide(&u(s)), NavDecision::Block, "{s}");
        }
        assert_eq!(
            decide(&u("https://accounts.google.com/signin")),
            NavDecision::Allow
        );
    }

    #[test]
    fn finish_only_on_top_level_youtube() {
        assert!(is_finish_page(&u("https://music.youtube.com/")));
        assert!(is_finish_page(&u("https://www.youtube.com/")));
        assert!(!is_finish_page(&u(
            "https://accounts.youtube.com/accounts/SetSID"
        )));
        assert!(!is_finish_page(&u("https://consent.youtube.com/m")));
        assert!(!is_finish_page(&u("https://accounts.google.com/")));
        assert!(!is_finish_page(&u("http://music.youtube.com/")));
    }

    #[test]
    fn loading_page_origins() {
        assert!(is_loading_page(&u("tauri://localhost/login-loading.html")));
        assert!(is_loading_page(&u(
            "http://tauri.localhost/login-loading.html"
        )));
        assert!(is_loading_page(&u(
            "http://localhost:1420/login-loading.html"
        )));
        assert!(!is_loading_page(&u("tauri://localhost/index.html")));
        assert!(!is_loading_page(&u("https://evil.com/login-loading.html")));
        assert!(!is_loading_page(&u(
            "http://localhost:9999/login-loading.html"
        )));
        assert!(!is_loading_page(&u(
            "http://tauri.localhost/x/login-loading.html"
        )));
        assert!(!is_loading_page(&u(
            "http://tauri.localhost:8080/login-loading.html"
        )));
    }

    #[test]
    fn only_google_owned_country_domains_count() {
        for h in [
            "google.pl",
            "accounts.google.co.uk",
            "www.google.com.br",
            "google.cat",
        ] {
            assert!(host_allowed(h), "{h}");
        }
        for h in [
            "google.co.xx",
            "google.com.zz",
            "google.qq",
            "evilgoogle.pl",
            "google.pl.evil.com",
        ] {
            assert!(!host_allowed(h), "{h}");
        }
    }

    #[test]
    fn start_url_matches_loading_page() {
        let html = include_str!("../../public/login-loading.html").replace("&amp;", "&");
        assert!(html.contains(
            "https://accounts.google.com/ServiceLogin?service=youtube&passive=true&continue=https%3A%2F%2Fmusic.youtube.com%2F"
        ));
    }
}
