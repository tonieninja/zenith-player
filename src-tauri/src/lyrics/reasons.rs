// Powody braku tekstu po ludzku.
use regex::{Regex, RegexSet, RegexSetBuilder};
use std::sync::LazyLock;

/// (wzorzec, klucz); "api" i "http" mają osobną logikę kodów, a lyrReasonTimeout wstawia liczbę sekund.
const RULES: &[(&str, &str)] = &[
    (r"Musixmatch request timed out", "lyrReasonMxmTimeout"),
    (r"timed out after (\d+)\s*s", "lyrReasonTimeout"),
    (r"^All lyrics sources are turned off$", "lyrReasonAllOff"),
    (
        r"^No lyrics found for this track$|^No entry in the LRCLib database",
        "lyrReasonNotFound",
    ),
    (r"no Lyrics tab on YouTube Music", "lyrReasonNoYtmTab"),
    (
        r"Lyrics tab exists but returned no text",
        "lyrReasonYtmEmpty",
    ),
    (r"Not in the Lyrics\.ovh database", "lyrReasonOvhMissing"),
    (r"Empty response from", "lyrReasonEmptyResponse"),
    (
        r"No matching track in the Musixmatch catalog",
        "lyrReasonMxmNoTrack",
    ),
    (r"Musixmatch returned no lyrics body", "lyrReasonMxmNoBody"),
    (
        r"\(captcha\)|cooling down after a captcha|token request is cooling down",
        "lyrReasonMxmCaptcha",
    ),
    (r"decoy track|restricted token", "lyrReasonMxmToken"),
    (
        r"Failed to get Musixmatch token|token\.get failed",
        "lyrReasonMxmTokenFail",
    ),
    (
        r"Musixmatch marks this track as instrumental",
        "lyrReasonMxmInstrumental",
    ),
    (
        r"signature is unavailable|signature secret not found",
        "lyrReasonMxmSecret",
    ),
    (r"Community API unavailable", "lyrReasonCommunityDown"),
    (r"API status (\d+)", "api"),
    (
        r"Genius (search was )?blocked|denied automated access",
        "lyrReasonGeniusBlocked",
    ),
    (r"No search result on Genius", "lyrReasonGeniusNoResult"),
    (
        r"No usable Genius result|did not return a close enough",
        "lyrReasonGeniusNoMatch",
    ),
    (
        r"Genius marks this track as instrumental",
        "lyrReasonGeniusInstrumental",
    ),
    (
        r"Genius marks this track as unreleased",
        "lyrReasonGeniusUnreleased",
    ),
    (r"lyrics could not be extracted", "lyrReasonExtractFailed"),
    (r"not signed in", "lyrReasonNeedsSignIn"),
    (
        r"request timed out|Failed to fetch|NetworkError|Load failed|network|error sending request|dns|connection",
        "lyrReasonNetwork",
    ),
    (r"HTTP\s*(\d{3})", "http"),
];

// jeden wspólny automat zamiast 26 osobnych po 30 KB
static ANY: LazyLock<RegexSet> = LazyLock::new(|| {
    RegexSetBuilder::new(RULES.iter().map(|r| r.0))
        .case_insensitive(true)
        .dfa_size_limit(0)
        .build()
        .expect("stałe wzorce")
});

static BOTH: LazyLock<Regex> = LazyLock::new(|| {
    super::rx(r"(?i)^(?:app|desktop) API:\s*(.*?);\s*(?:web|community) API:\s*(.*)$")
});

fn fill(s: &str, vars: &[(&str, &str)]) -> String {
    vars.iter()
        .fold(s.to_string(), |s, (k, v)| s.replace(&format!("{{{k}}}"), v))
}

fn one(raw: &str, t: &dyn Fn(&str) -> String) -> String {
    let text = raw.trim();
    if let Some(i) = ANY.matches(text).iter().next() {
        let (re, key) = RULES[i];
        // zbiór mówi tylko, który wzorzec pasuje; liczbę z tekstu, jeśli jakaś jest, wyciąga już on sam
        let own = re.contains(r"(\d").then(|| super::rx(&format!("(?i){re}")));
        let m = own.as_ref().and_then(|m| m.captures(text));
        let g = m.as_ref().and_then(|m| m.get(1)).map_or("", |g| g.as_str());
        return match key {
            "api" if g == "404" => t("lyrReasonApi404"),
            "api" => fill(&t("lyrReasonApiStatus"), &[("code", g)]),
            "http" => match g {
                "404" => t("lyrReasonHttp404"),
                "429" => t("lyrReasonHttp429"),
                _ if g.parse::<u32>().is_ok_and(|c| c >= 500) => {
                    fill(&t("lyrReasonHttp5xx"), &[("code", g)])
                }
                _ => fill(&t("lyrReasonHttp"), &[("code", g)]),
            },
            "lyrReasonTimeout" => fill(&t(key), &[("n", g)]),
            k => t(k),
        };
    }
    text.to_string()
}

/// Powód z `Failure::reason` w języku interfejsu; nieznany zostaje bez zmian.
pub fn reason_text(reason: &str) -> String {
    localize(reason, &|k| crate::i18n::current().get(k).to_string())
}

fn localize(reason: &str, t: &dyn Fn(&str) -> String) -> String {
    if reason.is_empty() {
        return String::new();
    }
    if let Some(m) = BOTH.captures(reason) {
        let (a, b) = (one(&m[1], t), one(&m[2], t));
        if a == b {
            return a;
        }
        return fill(&t("lyrReasonBoth"), &[("a", &a), ("b", &b)]);
    }
    one(reason, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_read_like_the_web() {
        let t = |k: &str| format!("{k}[{{n}}{{code}}]");
        assert_eq!(localize("", &t), "");
        assert_eq!(
            localize("LRCLib timed out after 8 s", &t),
            "lyrReasonTimeout[8{code}]"
        );
        assert_eq!(
            localize("No entry in the LRCLib database for this title/artist", &t),
            "lyrReasonNotFound[{n}{code}]"
        );
        assert_eq!(
            localize("LRCLib request timed out", &t),
            "lyrReasonNetwork[{n}{code}]"
        );
        assert_eq!(localize("HTTP 503", &t), "lyrReasonHttp5xx[{n}503]");
        assert_eq!(localize("http 429", &t), "lyrReasonHttp429[{n}{code}]");
        assert_eq!(localize("API status 404", &t), "lyrReasonApi404[{n}{code}]");
        assert_eq!(localize("  something odd ", &t), "something odd");
        let both = |k: &str| {
            if k == "lyrReasonBoth" {
                "{a}|{b}".into()
            } else {
                k.to_string()
            }
        };
        assert_eq!(
            localize("app API: dns error; web API: HTTP 404", &both),
            "lyrReasonNetwork|lyrReasonHttp404"
        );
        assert_eq!(
            localize("desktop API: dns; community API: network", &both),
            "lyrReasonNetwork"
        );
    }
}
