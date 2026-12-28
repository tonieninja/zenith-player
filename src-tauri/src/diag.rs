use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::Mutex;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub(crate) seq: u64,
    pub(crate) t: u64,
    pub(crate) level: Level,
    pub(crate) msg: String,
}

impl Entry {
    pub fn info(msg: &str) -> Self {
        Self {
            seq: 0,
            t: crate::now_secs(),
            level: Level::Info,
            msg: msg.into(),
        }
    }

    pub fn msg(&self) -> &str {
        &self.msg
    }

    pub fn t(&self) -> u64 {
        self.t
    }

    pub fn level(&self) -> Level {
        self.level
    }

    #[cfg(test)]
    pub fn at(t: u64, level: Level, msg: &str) -> Self {
        Self {
            seq: 0,
            t,
            level,
            msg: msg.into(),
        }
    }
}

static LOG: Mutex<VecDeque<Entry>> = Mutex::new(VecDeque::new());
// numer kolejny pod blokadą LOG; panel logów pobiera tylko wpisy nowsze od ostatnio widzianego
static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
const MAX_LINES: usize = 1000;
const MASK: &str = "<redacted>";

// bufor trafia do schowka i zgłoszeń, więc sekrety znikają już przy zapisie, a nie dopiero przy kopiowaniu
pub fn anonymize(line: &str) -> String {
    let s = scrub_urls(line);
    let s = scrub_pairs(&s);
    let s = scrub_blobs(&s);
    let s = scrub_emails(&s);
    scrub_home(&s)
}

fn url_end(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b')' | b'<' | b'>')
}

fn scrub_urls(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find("://") {
        let start = rest[..p]
            .bytes()
            .rposition(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-')))
            .map_or(0, |x| x + 1);
        if start == p {
            out.push_str(&rest[..p + 3]);
            rest = &rest[p + 3..];
            continue;
        }
        let end = rest[p..]
            .bytes()
            .position(url_end)
            .map_or(rest.len(), |x| p + x);
        out.push_str(&rest[..start]);
        out.push_str(&clean_url(&rest[start..end]));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

// z adresu googlevideo zostaje tylko format; IP, podpis, n i pot pozwoliłyby odtworzyć sesję
fn clean_url(u: &str) -> String {
    let u = u.split('#').next().unwrap_or(u);
    let (base, query) = u.split_once('?').unwrap_or((u, ""));
    let host_at = base.find("://").map_or(0, |p| p + 3);
    let host_end = base[host_at..]
        .find('/')
        .map_or(base.len(), |x| host_at + x);
    // u Discorda i Home Assistant hasłem jest sama ścieżka za /webhook
    let hook = base
        .find("/webhook")
        .and_then(|p| Some(p + 1 + base[p + 1..].find('/')?));
    let base = hook.map_or(base, |end| &base[..end]);
    // adresy HLS mają IP i podpis w ścieżce, nie w zapytaniu
    let hidden = ["/hls_playlist/", "/hls_variant/", "/videoplayback/"];
    let base = match hidden.iter().find_map(|h| Some(base.find(h)? + h.len())) {
        Some(end) if base[..host_end].ends_with(".googlevideo.com") => &base[..end],
        _ => base,
    };
    let mut out = match base[host_at..host_end].rfind('@') {
        Some(a) => format!("{}{MASK}{}", &base[..host_at], &base[host_at + a..]),
        None => base.to_string(),
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|kv| matches!(kv.split('=').next(), Some("itag" | "mime")))
        .collect();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    out
}

// Some(true): wartość to cały nagłówek do końca linii, bo ciasteczka i SAPISIDHASH mają w sobie spacje i średniki
fn secret_key(k: &str) -> Option<bool> {
    let k = k.to_ascii_lowercase();
    if matches!(k.as_str(), "cookie" | "set-cookie" | "authorization") {
        return Some(true);
    }
    let hit = [
        "sid",
        "token",
        "visitor",
        "sig",
        "auth",
        "pass",
        "secret",
        "login_info",
    ]
    .iter()
    .any(|p| k.contains(p));
    (hit || matches!(k.as_str(), "pot" | "key")).then_some(false)
}

fn value_end(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b'&' | b';' | b',' | b'"' | b'\'' | b')' | b'}' | b']')
}

fn scrub_pairs(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut copied = 0;
    let mut i = 0;
    while i < b.len() {
        // {:?} na parze nagłówka daje ("Authorization", "…")
        let pair =
            i > 0 && b[i - 1] == b'"' && [", \"", ", \\\""].iter().any(|p| s[i..].starts_with(p));
        if b[i] != b'=' && b[i] != b':' && !pair {
            i += 1;
            continue;
        }
        // klucz bywa w cudzysłowie, także escapowanym, gdy JSON siedzi w stringu wypisanym przez {:?}
        let k_end = match (
            i.checked_sub(2).map(|j| b[j]),
            i.checked_sub(1).map(|j| b[j]),
        ) {
            (Some(b'\\'), Some(b'"')) => i - 2,
            (_, Some(b'"')) => i - 1,
            _ => i,
        };
        let k_start = b[..k_end]
            .iter()
            .rposition(|&c| !(c.is_ascii_alphanumeric() || c == b'_' || c == b'-'))
            .map_or(0, |x| x + 1);
        let Some(whole) = secret_key(&s[k_start..k_end]) else {
            i += 1;
            continue;
        };
        let mut v = i + 1;
        while v < b.len() && b[v] == b' ' {
            v += 1;
        }
        // {:?} na Option<String> i serde Value daje Some("…") i String("…")
        for wrap in ["Some(", "String("] {
            if s[v..].starts_with(wrap) {
                v += wrap.len();
            }
        }
        let escaped = s[v..].starts_with("\\\"");
        let quoted = escaped || b.get(v) == Some(&b'"');
        if quoted {
            v += if escaped { 2 } else { 1 };
        }
        let end = b[v..]
            .iter()
            .position(|&c| match (quoted, whole) {
                (true, _) => c == if escaped { b'\\' } else { b'"' },
                (false, true) => c == b'\n',
                (false, false) => value_end(c),
            })
            .map_or(b.len(), |x| v + x);
        if end > v {
            out.push_str(&s[copied..v]);
            out.push_str(MASK);
            copied = end;
        }
        i = end.max(i + 1);
    }
    out.push_str(&s[copied..]);
    out
}

// PoToken czy podpis bez nazwy klucza to długi ciąg base64; 44 znaki to więcej niż ID playlisty i albumu
fn scrub_blobs(s: &str) -> String {
    let b = s.as_bytes();
    let tok = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'%' | b'=' | b'+');
    let mut out = String::with_capacity(s.len());
    let mut copied = 0;
    let mut i = 0;
    while i < b.len() {
        if !tok(b[i]) {
            i += 1;
            continue;
        }
        let end = b[i..]
            .iter()
            .position(|&c| !tok(c))
            .map_or(b.len(), |x| i + x);
        let run = &b[i..end];
        if run.len() >= 44
            && run.iter().any(u8::is_ascii_digit)
            && run.iter().any(u8::is_ascii_uppercase)
            && run.iter().any(u8::is_ascii_lowercase)
        {
            out.push_str(&s[copied..i]);
            out.push_str(MASK);
            copied = end;
        }
        i = end;
    }
    out.push_str(&s[copied..]);
    out
}

fn scrub_emails(s: &str) -> String {
    let b = s.as_bytes();
    let local = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'%' | b'+' | b'-');
    let mut out = String::with_capacity(s.len());
    let mut copied = 0;
    let mut i = 0;
    while let Some(off) = s[i..].find('@') {
        let at = i + off;
        let start = b[copied..at]
            .iter()
            .rposition(|&c| !local(c))
            .map_or(copied, |x| copied + x + 1);
        let dom_end = b[at + 1..]
            .iter()
            .position(|&c| !(c.is_ascii_alphanumeric() || c == b'.' || c == b'-'))
            .map_or(b.len(), |x| at + 1 + x);
        let dom = s[at + 1..dom_end].trim_end_matches('.');
        i = at + 1;
        if start < at && dom.contains('.') && !dom.starts_with('.') {
            out.push_str(&s[copied..start]);
            out.push_str("<email>");
            copied = at + 1 + dom.len();
            i = copied;
        }
    }
    out.push_str(&s[copied..]);
    out
}

// nazwa konta w Windows bywa ze spacją, więc kończy ją dopiero ukośnik, cudzysłów albo interpunkcja
fn scrub_home(s: &str) -> String {
    let b = s.as_bytes();
    let low = s.to_ascii_lowercase();
    let sep = |c: u8| c == b'/' || c == b'\\';
    let name_end = |c: u8| {
        sep(c)
            || matches!(
                c,
                b'"' | b'\'' | b')' | b'<' | b'>' | b':' | b';' | b',' | b'\n' | b'\r' | b'\t'
            )
    };
    let mut out = String::with_capacity(s.len());
    let mut copied = 0;
    let mut i = 0;
    while i < b.len() {
        let dir = ["users", "home", "media"]
            .into_iter()
            .find(|d| sep(b[i]) && low[i + 1..].starts_with(d));
        let Some(dir) = dir else {
            i += 1;
            continue;
        };
        let mut n = i + 1 + dir.len();
        if !b.get(n).is_some_and(|&c| sep(c)) {
            i += 1;
            continue;
        }
        // {:?} podwaja ukośniki: C:\\Users\\jan
        while b.get(n).is_some_and(|&c| sep(c)) {
            n += 1;
        }
        let end = b[n..]
            .iter()
            .position(|&c| name_end(c))
            .map_or(b.len(), |x| n + x);
        if end > n {
            out.push_str(&s[copied..n]);
            out.push_str("<user>");
            copied = end;
        }
        i = end.max(i + 1);
    }
    out.push_str(&s[copied..]);
    out
}

fn push(level: Level, line: String) {
    let mut msg = anonymize(&line);
    // adres lokalnego proxy ma w ścieżce token, który otwiera strumienie każdemu procesowi na tym komputerze
    if let Some(t) = crate::stream_proxy::token_if_set() {
        msg = msg.replace(t, MASK);
    }
    // stderr aplikacji z menu na Linuksie ląduje w journald, czytelnym dla innych programów użytkownika
    // okno Windows bez konsoli ma stderr w pliku awarii (crash.rs), który ma łapać tylko ostatnie słowa przed abort
    if cfg!(any(debug_assertions, not(windows)))
        && (level != Level::Debug || crate::debug_log_enabled())
    {
        use std::io::Write as _;
        // eprintln! panikuje, gdy stderr nie przyjmuje zapisu, a druga panika w hooku paniki kończy się abort
        let _ = writeln!(std::io::stderr(), "{msg}");
    }
    let mut g = LOG.lock().unwrap_or_else(|p| p.into_inner());
    if g.len() >= MAX_LINES {
        g.pop_front();
    }
    let entry = Entry {
        seq: next_seq(),
        t: crate::now_secs(),
        level,
        msg,
    };
    g.push_back(entry.clone());
    drop(g);
    crate::report::write(&entry);
}

/// Numer ostatniego wpisu: lista w oknie czyta dziennik od nowa tylko wtedy, gdy urósł.
pub fn last_seq() -> u64 {
    SEQ.load(std::sync::atomic::Ordering::Relaxed)
}

fn next_seq() -> u64 {
    SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

/// Wstawia wpisy sprzed restartu na początek i oddaje te, które zdążyły powstać przed otwarciem pliku.
pub fn restore(before: Vec<Entry>) -> Vec<Entry> {
    let mut g = LOG.lock().unwrap_or_else(|p| p.into_inner());
    let early: Vec<Entry> = g.drain(..).collect();
    let all = before.into_iter().chain(early.iter().cloned());
    g.extend(all.map(|e| Entry {
        seq: next_seq(),
        ..e
    }));
    early
}

pub fn log(line: String) {
    push(Level::Info, line);
}

pub fn warn(line: String) {
    push(Level::Warn, line);
}

pub fn error(line: String) {
    push(Level::Error, line);
}

// zbierane zawsze; na stderr tylko z ZENITH_DEBUG, żeby nie zalewać konsoli
pub fn debug(line: String) {
    push(Level::Debug, line);
}

pub fn diag_logs(after: Option<u64>) -> Vec<Entry> {
    let after = after.unwrap_or(0);
    let g = LOG.lock().unwrap_or_else(|p| p.into_inner());
    g.iter().filter(|e| e.seq > after).cloned().collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NerdStats {
    source: &'static str,
    client: Option<String>,
    itag: Option<String>,
    refusals: Option<String>,
    #[serde(flatten)]
    engine: Option<crate::native_audio::Nerd>,
}

fn source_of(src: &str) -> &'static str {
    if src.contains("/offline/") || src.contains("/lossless/") {
        "local"
    } else if src.contains("/server/") {
        "server"
    } else if src.contains("/zenith/") {
        "stream"
    } else if src.starts_with("spotify://") {
        "spotify"
    } else {
        "other"
    }
}

/// Odmowy YouTube od startu programu, gotowe do pokazania.
pub fn refusals() -> String {
    let [limit, denied, bot] = crate::pace::refusals();
    format!("429: {limit} · 403: {denied} · bot: {bot}")
}

/// Statystyki grającej talii jako JSON.
pub fn nerd_stats_now() -> serde_json::Value {
    serde_json::to_value(nerd_stats(crate::native_audio::active_src())).unwrap_or_default()
}

pub fn nerd_stats(src: String) -> NerdStats {
    let source = source_of(&src);
    let id = src.rsplit('/').next().unwrap_or_default();
    let up = (source == "stream")
        .then(|| crate::stream_proxy::current_upstream(id))
        .flatten();
    // googlevideo zapisuje w adresie klienta Innertube (c=), który wydał ten strumień
    let param = |k| {
        up.as_ref()
            .and_then(|u| crate::player::query_param(&u.url, k))
    };
    NerdStats {
        source,
        client: param("c"),
        itag: param("itag"),
        refusals: up.is_some().then(refusals),
        engine: crate::native_audio::nerd(&src),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_stderr_does_not_end_the_program() {
        use std::process::{Command, Stdio};
        const NAME: &str = "diag::tests::a_closed_stderr_does_not_end_the_program";
        if std::env::var_os("ZENITH_MUTE_CHILD").is_some() {
            let _ = std::io::stdin().read_line(&mut String::new());
            return error("nobody reads this".into());
        }
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--nocapture", NAME])
            .env("ZENITH_MUTE_CHILD", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // koniec stdin puszcza proces potomny, kiedy jego stderr nie ma już czytelnika
        drop(child.stderr.take());
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
    }

    #[test]
    fn query_strings_never_reach_the_log() {
        let raw = "[Zenith] proxy upstream error (abc): error sending request for url (https://rr1---sn-x.googlevideo.com/videoplayback?expire=1&ip=1.2.3.4&itag=251&sig=AOq0&n=xyz&mime=audio%2Fwebm&pot=MnQx#frag)";
        assert_eq!(
            anonymize(raw),
            "[Zenith] proxy upstream error (abc): error sending request for url (https://rr1---sn-x.googlevideo.com/videoplayback?itag=251&mime=audio%2Fwebm)"
        );
        assert_eq!(
            anonymize("[Zenith] innertube VISIONOS ok for dQw4w9WgXcQ in 0.4 s"),
            "[Zenith] innertube VISIONOS ok for dQw4w9WgXcQ in 0.4 s"
        );
        assert_eq!(
            anonymize("(https://discord.com/api/webhooks/12/aB-c) failed"),
            "(https://discord.com/api/webhooks) failed"
        );
        assert_eq!(
            anonymize("(https://manifest.googlevideo.com/api/manifest/hls_playlist/expire/1/ip/1.2.3.4/sig/AO/playlist/index.m3u8)"),
            "(https://manifest.googlevideo.com/api/manifest/hls_playlist/)"
        );
        assert_eq!(
            anonymize("proxy http://jan:haslo@10.0.0.1:8080/x?key=1"),
            "proxy http://<redacted>@10.0.0.1:8080/x"
        );
    }

    #[test]
    fn secrets_and_personal_data_are_masked() {
        let cases = [
            (
                "send failed, Cookie: SID=abc; HSID=def; __Secure-3PSID=ghi",
                "send failed, Cookie: <redacted>",
            ),
            (
                "authorization: SAPISIDHASH 1700000000_deadbeef",
                "authorization: <redacted>",
            ),
            (
                r#"[("Authorization", "SAPISIDHASH 1_ab"), ("hl", "pl")]"#,
                r#"[("Authorization", "<redacted>"), ("hl", "pl")]"#,
            ),
            (
                "SAPISID=xyz123; PREF=f6=40",
                "SAPISID=<redacted>; PREF=f6=40",
            ),
            (
                r#"ctx {"visitorData":"CgtZb3VyVmlzaXQ","hl":"pl"}"#,
                r#"ctx {"visitorData":"<redacted>","hl":"pl"}"#,
            ),
            ("poToken=abc-def_1 ok", "poToken=<redacted> ok"),
            ("signature: 0A1B.2C3D", "signature: <redacted>"),
            (
                "po token MnQxYTJiM2M0ZDVlNmY3ZzhoOWkwajFrMmwzbTRuNW82cDdx minted",
                "po token <redacted> minted",
            ),
            (
                "playlist PLrAXtmErZgOeiKm4sgNOknGvNjby9efdf",
                "playlist PLrAXtmErZgOeiKm4sgNOknGvNjby9efdf",
            ),
            ("account jan.kowalski+yt@example.com.", "account <email>."),
            (
                r"open C:\Users\Jan Kowalski\Music\a.flac failed",
                r"open C:\Users\<user>\Music\a.flac failed",
            ),
            (
                r#"path "C:\\Users\\jan\\AppData\\Roaming""#,
                r#"path "C:\\Users\\<user>\\AppData\\Roaming""#,
            ),
            (
                "file:///home/jan/Music/x.opus and /Users/ola/Music",
                "file:///home/<user>/Music/x.opus and /Users/<user>/Music",
            ),
            (
                r#"req po_token: Some("MnQxYTJi"), hl: "pl""#,
                r#"req po_token: Some("<redacted>"), hl: "pl""#,
            ),
            (
                r#"ctx {"visitorData": String("Cgt0ab"), "a": 1}"#,
                r#"ctx {"visitorData": String("<redacted>"), "a": 1}"#,
            ),
            (
                r#"body "{\"visitorData\":\"Cgt0ab\",\"hl\":\"pl\"}""#,
                r#"body "{\"visitorData\":\"<redacted>\",\"hl\":\"pl\"}""#,
            ),
            (
                "/run/media/jan/Muzyka/a.flac",
                "/run/media/<user>/Muzyka/a.flac",
            ),
            (
                "[zaudio] deck0 seek 12.50 took 30ms",
                "[zaudio] deck0 seek 12.50 took 30ms",
            ),
        ];
        for (raw, want) in cases {
            assert_eq!(anonymize(raw), want, "{raw}");
        }
    }

    #[test]
    fn keeps_only_the_newest_lines_with_levels() {
        for i in 0..(MAX_LINES + 5) {
            log(format!("line {i}"));
        }
        warn("a warning".into());
        debug("a detail".into());
        let all = diag_logs(None);
        assert!(all.len() <= MAX_LINES);
        let last = all.last().map(|e| e.seq).unwrap();
        log("one more".into());
        let fresh = diag_logs(Some(last));
        assert!(fresh.iter().all(|e| e.seq > last));
        assert!(fresh.iter().any(|e| e.msg == "one more"));
        assert!(!all.iter().any(|e| e.msg == "line 0"));
        let has = |l: Level, m: &str| all.iter().any(|e| e.level == l && e.msg == m);
        assert!(has(Level::Info, &format!("line {}", MAX_LINES + 4)));
        assert!(has(Level::Warn, "a warning"));
        assert!(has(Level::Debug, "a detail"));
    }

    #[test]
    fn source_follows_the_proxy_route() {
        assert_eq!(source_of("http://127.0.0.1:5/offline/t/abc"), "local");
        assert_eq!(source_of("http://127.0.0.1:5/zenith/t/abc"), "stream");
        assert_eq!(source_of(""), "other");
    }
}
