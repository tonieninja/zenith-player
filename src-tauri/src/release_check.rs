// Najnowsze wydanie z GitHuba albo z kanału próbnego strony.
use serde_json::Value;

const LATEST: &str = "https://api.github.com/repos/tonieninja/zenith-player/releases/latest";
// ten sam plik czyta updater.rs
const BETA_FEED: &str = "https://zenithplayer.me/beta/latest.json";
pub const RELEASES: &str = "https://github.com/tonieninja/zenith-player/releases";

#[derive(Debug, PartialEq, Clone)]
pub enum Release {
    Newer {
        tag: String,
        url: String,
        notes: Vec<String>,
        /// Sekundy od 1970; None, gdy źródło nie podało daty.
        published: Option<i64>,
    },
    Current(String),
    Ahead(String),
    Missing,
}

// wersja próbna (4.11.0-rc.2) jest starsza od gotowej, więc gotowa dostaje na końcu największy numer
fn parse(v: &str) -> [u64; 4] {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = v.split_once('-').map_or((v, None), |(c, p)| (c, Some(p)));
    let mut out = [0, 0, 0, u64::MAX];
    for (i, p) in core.split('.').take(3).enumerate() {
        out[i] = p.parse().unwrap_or(0);
    }
    if let Some(pre) = pre {
        let digits: String = pre
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(char::is_ascii_digit)
            .collect();
        out[3] = digits.parse().unwrap_or(0);
    }
    out
}

/// Tekst bez znaków markdown; z odnośnika zostaje jego nazwa.
fn plain(l: &str) -> String {
    let mut s = l.replace("**", "").replace('`', "");
    while let Some((at, mid, end)) = s.find("](").and_then(|mid| {
        let end = mid + s[mid..].find(')')?;
        Some((s[..mid].rfind('[')?, mid, end))
    }) {
        s = format!("{}{}{}", &s[..at], &s[at + 1..mid], &s[end + 1..]);
    }
    let c: Vec<char> = s.chars().collect();
    let word = |i: Option<usize>| {
        i.and_then(|i| c.get(i))
            .is_some_and(|c| c.is_alphanumeric())
    };
    let mark = |i: usize| c[i] == '_' && !(word(i.checked_sub(1)) && word(Some(i + 1)));
    let kept = (0..c.len()).filter(|i| !mark(*i));
    kept.map(|i| c[i]).collect::<String>().trim().to_string()
}

/// Najwyżej 8 punktów opisu wydania; zwykłe akapity (linki, zastrzeżenia) tylko wtedy, gdy punktów nie ma.
fn notes(data: &Value) -> Vec<String> {
    let text = data["notes"].as_str().or(data["body"].as_str());
    let lines: Vec<&str> = text.unwrap_or_default().lines().map(str::trim).collect();
    let point = |l: &&str| l.strip_prefix("- ").or(l.strip_prefix("* ")).map(plain);
    let mut out: Vec<String> = lines.iter().filter_map(point).collect();
    if out.is_empty() {
        let text = lines
            .iter()
            .filter(|l| !l.starts_with(['#', '<', '!', '|', '>', '-']));
        out = text.map(|l| plain(l)).collect();
    }
    out.retain(|l| !l.is_empty());
    out.truncate(8);
    out
}

fn classify(current: &str, data: &Value) -> Release {
    let tag = data["tag_name"]
        .as_str()
        .map(str::to_string)
        .or_else(|| data["version"].as_str().map(|v| format!("v{v}")))
        .unwrap_or_default()
        .trim()
        .to_string();
    if tag.is_empty() {
        return Release::Missing;
    }
    let (latest, now) = (parse(&tag), parse(current));
    if latest > now {
        // adres otwiera przeglądarka systemu, a „file://” z podstawionej odpowiedzi uruchomiłby program
        let url = data["html_url"]
            .as_str()
            .filter(|u| u.starts_with(RELEASES))
            .map_or_else(|| format!("{RELEASES}/tag/{tag}"), str::to_string);
        let date = data["published_at"].as_str().or(data["pub_date"].as_str());
        Release::Newer {
            tag,
            url,
            notes: notes(data),
            published: date.and_then(crate::updater::seconds),
        }
    } else if now > latest {
        Release::Ahead(tag)
    } else {
        Release::Current(tag)
    }
}

// API ma limit zapytań na adres IP i bywa blokowane; plik z wydania i strona odpowiadają wtedy dalej
const STABLE: [&str; 3] = [LATEST, crate::updater::FEED, BETA_FEED];

async fn ask(http: &crate::player::Http, source: &str) -> Result<Option<Value>, String> {
    let req = http
        .get(source)
        .header("Accept", "application/vnd.github+json");
    let res = req.send().await.map_err(|e| e.to_string())?;
    let status = res.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(format!("{source}: HTTP {status}"));
    }
    res.json().await.map(Some).map_err(|e| e.to_string())
}

/// Odpowiedź jednego źródła albo None, gdy trzeba pytać następne; plik ze strony miewa wersję próbną.
fn settle(current: &str, beta: bool, got: Option<&Value>) -> Option<Release> {
    let rel = classify(current, got?);
    let early = |tag: &str| !beta && tag.contains('-');
    match &rel {
        Release::Missing => None,
        Release::Newer { tag, .. } | Release::Ahead(tag) | Release::Current(tag) if early(tag) => {
            None
        }
        _ => Some(rel),
    }
}

async fn first(current: &str, beta: bool, sources: &[&str]) -> Result<Release, String> {
    let http = crate::player::client("ZenithPlayer", 10, true).ok_or("no http client")?;
    let mut failed = None;
    for source in sources {
        match ask(&http, source).await {
            Ok(got) => {
                if let Some(rel) = settle(current, beta, got.as_ref()) {
                    return Ok(rel);
                }
            }
            Err(e) => failed = Some(e),
        }
    }
    failed.map_or(Ok(Release::Missing), Err)
}

type Found = Result<Release, String>;

// strona składa plik próbny kilka minut po wydaniu, więc gotowe wydanie bywa od niego nowsze
fn newest(stable: Found, early: Found) -> Found {
    let tag = |f: &Found| match f {
        Ok(Release::Newer { tag, .. }) => Some(parse(tag)),
        _ => None,
    };
    match (tag(&stable), tag(&early)) {
        (a, Some(b)) if a.is_none_or(|a| b > a) => early,
        (None, None) if stable.is_err() => early,
        _ => stable,
    }
}

pub async fn check(current: &str, beta: bool) -> Result<Release, String> {
    let stable = first(current, false, &STABLE).await;
    if !beta {
        return stable;
    }
    newest(stable, first(current, true, &[BETA_FEED]).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_early_version_never_answers_for_a_finished_one() {
        let v = |v: &str| json!({ "version": v });
        assert_eq!(settle("5.0.2", false, Some(&v("5.1.0-rc.1"))), None);
        assert!(settle("5.0.2", true, Some(&v("5.1.0-rc.1"))).is_some());
        assert!(settle("5.0.2", false, Some(&v("5.1.0"))).is_some());
        assert_eq!(
            settle("5.0.2", false, None),
            None,
            "404 asks the next source"
        );
        let found = |v: &str| Ok(classify("5.0.2", &json!({ "version": v })));
        assert_eq!(newest(found("5.1.0"), found("5.1.0-rc.1")), found("5.1.0"));
        assert_eq!(
            newest(found("5.1.0"), found("5.2.0-rc.1")),
            found("5.2.0-rc.1")
        );
        assert_eq!(
            newest(Err("offline".into()), found("5.0.2")),
            found("5.0.2")
        );
        assert_eq!(
            newest(found("5.0.2"), Err("offline".into())),
            found("5.0.2")
        );
    }

    #[test]
    fn notes_are_the_points_without_markdown() {
        let body = "Questions: [Discord](https://discord.gg/x).\n\n- The _Memory_ column of a_b\n- See the [list](https://x.y) and `this`\n\nNot affiliated.";
        let want = ["The Memory column of a_b", "See the list and this"];
        assert_eq!(notes(&json!({ "body": body })), want);
        assert_eq!(
            notes(&json!({ "body": "## New\nJust text (a) [b]" })),
            ["Just text (a) [b]"]
        );
    }

    #[test]
    fn releases_compare_like_the_web_window() {
        let newer = classify(
            "4.10.3",
            &json!({
                "tag_name": "v5.0.0", "html_url": "file:///C:/x.exe",
                "body": "## New\r\n- **Native** window\r\n* `Faster`\r\n\r\n![x](y)\r\n---\r\nPlain", "published_at": "2026-12-25T10:39:55Z",
            }),
        );
        assert_eq!(
            newer,
            Release::Newer {
                tag: "v5.0.0".into(),
                url: format!("{RELEASES}/tag/v5.0.0"),
                notes: vec!["Native window".into(), "Faster".into()],
                published: Some(1_798_195_195),
            }
        );
        assert_eq!(
            classify("5.0.0", &json!({ "version": "5.0.0-rc.3" })),
            Release::Ahead("v5.0.0-rc.3".into())
        );
        assert!(matches!(
            classify("5.0.0-rc.3", &json!({ "version": "5.0.0-rc.10" })),
            Release::Newer { .. }
        ));
        assert_eq!(
            classify("5.0.0", &json!({ "tag_name": "v5.0.0" })),
            Release::Current("v5.0.0".into())
        );
        assert_eq!(classify("5.0.0", &json!({})), Release::Missing);
    }
}
