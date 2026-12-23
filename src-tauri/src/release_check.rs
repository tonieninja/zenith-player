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

/// Najwyżej 8 punktów opisu wydania, bez nagłówków, obrazków i znaków markdown.
fn notes(data: &Value) -> Vec<String> {
    let text = data["notes"].as_str().or(data["body"].as_str());
    text.unwrap_or_default()
        .lines()
        .map(|l| l.trim().replace("**", "").replace('`', ""))
        .map(|l| {
            l.trim_start_matches("- ")
                .trim_start_matches("* ")
                .trim()
                .to_string()
        })
        .filter(|l| !l.is_empty() && !l.starts_with(['#', '<', '!', '|', '>', '-']))
        .take(8)
        .collect()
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
        Release::Newer {
            tag,
            url,
            notes: notes(data),
        }
    } else if now > latest {
        Release::Ahead(tag)
    } else {
        Release::Current(tag)
    }
}

/// Kanał próbny bez pliku na stronie (404) wraca do wydań z GitHuba.
pub async fn check(current: &str, beta: bool) -> Result<Release, String> {
    let http = crate::player::client("ZenithPlayer", 10, true).ok_or("no http client")?;
    let mut source = if beta { BETA_FEED } else { LATEST };
    loop {
        let res = http
            .get(source)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = res.status();
        if status == reqwest::StatusCode::NOT_FOUND && source == BETA_FEED {
            source = LATEST;
            continue;
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(Release::Missing);
        }
        if !status.is_success() {
            return Err(format!("GitHub HTTP {status}"));
        }
        let data: Value = res.json().await.map_err(|e| e.to_string())?;
        return Ok(classify(current, &data));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn releases_compare_like_the_web_window() {
        let newer = classify(
            "4.10.3",
            &json!({
                "tag_name": "v5.0.0", "html_url": "file:///C:/x.exe",
                "body": "## New\r\n- **Native** window\r\n* `Faster`\r\n\r\n![x](y)\r\n---\r\nPlain",
            }),
        );
        assert_eq!(
            newer,
            Release::Newer {
                tag: "v5.0.0".into(),
                url: format!("{RELEASES}/tag/v5.0.0"),
                notes: vec!["Native window".into(), "Faster".into(), "Plain".into()],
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
