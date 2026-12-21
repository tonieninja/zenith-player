use super::parse::{last_url, non_empty, runs_text, says_logged_out};
use super::*;

const HOST: &str = "https://www.youtube.com";
// tyle kont Google mieści w jednym logowaniu
const MAX_ACCOUNTS: u8 = 10;

#[derive(Serialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    #[serde(flatten)]
    who: Identity,
    name: String,
    handle: Option<String>,
    email: Option<String>,
    avatar: Option<String>,
    active: bool,
}

/// Kanały z `accounts_list`; kształt otoczki YouTube zmienia, więc liczą się same wpisy.
fn channels(page: &Value, auth_user: u8) -> Vec<Channel> {
    fn walk(node: &Value, auth_user: u8, email: &mut Option<String>, out: &mut Vec<Channel>) {
        match node {
            Value::Array(a) => a.iter().for_each(|v| walk(v, auth_user, email, out)),
            Value::Object(o) => {
                if let Some(h) = o.get("googleAccountHeaderRenderer") {
                    *email = non_empty(&runs_text(&h["email"]));
                }
                for key in ["accountItem", "accountItemRenderer"] {
                    out.extend(o.get(key).and_then(|i| channel(i, auth_user, email)));
                }
                // e-mail konta stoi w nagłówku za listą jego kanałów
                let (heads, rest): (Vec<_>, Vec<_>) = o.iter().partition(|(k, _)| *k == "header");
                for (_, v) in heads.into_iter().chain(rest) {
                    walk(v, auth_user, email, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(page, auth_user, &mut None, &mut out);
    out
}

fn channel(item: &Value, auth_user: u8, email: &Option<String>) -> Option<Channel> {
    if truthy(item.get("isDisabled")) {
        return None;
    }
    let tokens = &item["serviceEndpoint"]["selectActiveIdentityEndpoint"]["supportedTokens"];
    let token = |kind: &str, field: &str| {
        let found = tokens
            .as_array()?
            .iter()
            .find_map(|t| t[kind][field].as_str())?;
        non_empty(found)
    };
    // „marka||konto” przy kanale marki, „||konto” albo „konto||” przy głównym
    let sync = token("datasyncIdToken", "datasyncIdToken").unwrap_or_default();
    let (first, second) = sync.split_once("||").unwrap_or((&sync, ""));
    let brand = (!second.is_empty()).then_some(first).and_then(non_empty);
    let page_id = token("pageIdToken", "pageId").or(brand).unwrap_or_default();
    Some(Channel {
        name: non_empty(&runs_text(&item["accountName"]))?,
        handle: non_empty(&runs_text(&item["channelHandle"])),
        email: email.clone(),
        avatar: last_url(&item["accountPhoto"]["thumbnails"]),
        active: false,
        who: Identity {
            auth_user,
            page_id,
            sync_id: if first.is_empty() { second } else { first }.into(),
        },
    })
}

// przełącznik kanałów oddaje www.youtube.com; YouTube Music zna tylko bieżący kanał
async fn list(ctx: &Ctx, auth_user: u8) -> Result<Vec<Channel>, String> {
    let web = crate::player::spec(crate::player::Client::Web);
    let client = json!({ "clientName": web.name, "clientVersion": web.version, "hl": ctx.lang.hl });
    let body = json!({
        "context": { "client": client },
        "requestType": "ACCOUNTS_LIST_REQUEST_TYPE_CHANNEL_SWITCHER",
        "callCircumstance": "SWITCHING_USERS_FULL",
    });
    let auth = crate::ytm_api::sapisid_authorization(&ctx.cookie, HOST, crate::now_secs());
    if auth.is_empty() {
        return Err(SESSION_EXPIRED.into());
    }
    let (user, accept) = (auth_user.to_string(), ctx.lang.accept_language());
    let headers = [
        ("Content-Type", "application/json"),
        ("Origin", HOST),
        ("X-Origin", HOST),
        ("User-Agent", UA),
        ("Accept-Language", accept.as_str()),
        ("Cookie", ctx.cookie.as_str()),
        ("Authorization", auth.as_str()),
        ("X-Goog-AuthUser", user.as_str()),
    ];
    let url = format!("{HOST}/youtubei/v1/account/accounts_list?prettyPrint=false");
    let send = ctx.http.post(&url, &headers, body.to_string());
    let reply = tokio::time::timeout(Duration::from_secs(10), send)
        .await
        .map_err(|_| "accounts_list timed out")??;
    if reply.status == 401 || says_logged_out(&reply.body) {
        return Err(SESSION_EXPIRED.into());
    }
    if !reply.ok() {
        return Err(format!("accounts_list HTTP {}", reply.status));
    }
    Ok(channels(&parse_json(&reply)?, auth_user))
}

async fn all(ctx: &Ctx) -> Result<Vec<Channel>, String> {
    let mut found: Vec<Channel> = Vec::new();
    for n in 0..MAX_ACCOUNTS {
        let got = match list(ctx, n).await {
            Ok(got) => got,
            Err(e) if n == 0 => return Err(e),
            Err(_) => break,
        };
        // numer bez konta może wrócić z listą konta 0
        let same = |a: &Channel, b: &Channel| {
            a.who.sync_id == b.who.sync_id && a.who.page_id == b.who.page_id && a.name == b.name
        };
        let fresh: Vec<Channel> = got
            .into_iter()
            .filter(|c| !found.iter().any(|f| same(f, c)))
            .collect();
        if fresh.is_empty() {
            break;
        }
        found.extend(fresh);
    }
    for c in &mut found {
        c.active = c.who.auth_user == ctx.who.auth_user && c.who.page_id == ctx.who.page_id;
    }
    Ok(found)
}

#[tauri::command]
pub async fn account_channels(webview: Webview, lang: String) -> Result<Vec<Channel>, String> {
    all(&Ctx::new(&webview, &lang)?).await
}

/// Kanały dla okna natywnego, w kształcie z `account_channels` (camelCase, identyfikator spłaszczony).
pub async fn account_channels_native() -> Result<Value, String> {
    let (ctx, _) = super::native::native()?;
    serde_json::to_value(all(&ctx).await?).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::super::tests::ctx;
    use super::*;
    use crate::lyrics::http::fake;
    use std::sync::Arc;

    fn item(name: &str, page: &str, sync: &str) -> Value {
        json!({ "accountItem": {
            "accountName": { "simpleText": name },
            "channelHandle": { "simpleText": format!("@{name}") },
            "accountPhoto": { "thumbnails": [{ "url": "s" }, { "url": "https://yt3.ggpht.com/a" }] },
            "isSelected": page.is_empty(),
            "serviceEndpoint": { "selectActiveIdentityEndpoint": { "supportedTokens": [
                { "pageIdToken": { "pageId": page } },
                { "datasyncIdToken": { "datasyncIdToken": sync } },
            ]}},
        }})
    }

    fn page(email: &str, items: Vec<Value>) -> Value {
        let section = json!({ "accountItemSectionRenderer": { "contents": items } });
        json!({ "actions": [{ "getMultiPageMenuAction": { "menu": { "multiPageMenuRenderer": {
            "sections": [{ "accountSectionListRenderer": {
                "contents": [section],
                "header": { "googleAccountHeaderRenderer": { "email": { "simpleText": email } } },
            }}],
        }}}}]})
    }

    type Asked = Arc<Mutex<Vec<(String, Vec<(String, String)>)>>>;

    fn google(accounts: Vec<Value>) -> (Http, Asked) {
        let asked = Asked::default();
        let seen = asked.clone();
        let (http, _) = fake::serve(move |r| {
            seen.lock()
                .unwrap()
                .push((r.url.clone(), r.headers.clone()));
            let user = r.headers.iter().find(|(k, _)| k == "x-goog-authuser");
            let n: usize = user.unwrap().1.parse().unwrap();
            fake::json(200, accounts.get(n).unwrap_or(&accounts[0]).clone())
        });
        (http, asked)
    }

    const SIGNED: &str = "SAPISID=abc; SID=1";

    #[tokio::test]
    async fn lists_brand_channels_and_the_other_google_accounts() {
        let (http, asked) = google(vec![
            page(
                "ala@example.com",
                vec![item("Ala", "", "||u1"), item("Band", "10203", "10203||u1")],
            ),
            page("bob@example.com", vec![item("Bob", "", "u2||")]),
        ]);
        let mut c = ctx(SIGNED, http, "en");
        c.who.page_id = "10203".into();
        let got = all(&c).await.unwrap();
        let short: Vec<_> = got
            .iter()
            .map(|c| {
                (
                    c.name.as_str(),
                    c.who.auth_user,
                    c.who.page_id.as_str(),
                    c.who.sync_id.as_str(),
                )
            })
            .collect();
        assert_eq!(
            short,
            [
                ("Ala", 0, "", "u1"),
                ("Band", 0, "10203", "10203"),
                ("Bob", 1, "", "u2")
            ]
        );
        let active: Vec<_> = got.iter().filter(|c| c.active).map(|c| &c.name).collect();
        assert_eq!(active, ["Band"]);
        assert_eq!(got[2].email.as_deref(), Some("bob@example.com"));
        assert_eq!(got[0].avatar.as_deref(), Some("https://yt3.ggpht.com/a"));
        let asked = asked.lock().unwrap();
        // trzecie pytanie wraca z kontem 0, więc kolejnych już nie ma
        assert_eq!(asked.len(), 3);
        assert!(asked[0]
            .0
            .starts_with("https://www.youtube.com/youtubei/v1/account/accounts_list"));
        assert!(asked[0].1.iter().all(|(k, _)| k != "x-goog-pageid"));
    }

    #[test]
    fn a_brand_without_a_page_id_takes_it_from_the_sync_id() {
        let got = channels(
            &json!([item("Ala", "", "||u1"), item("Band", "", "777||u1")]),
            0,
        );
        let pages: Vec<_> = got.iter().map(|c| c.who.page_id.as_str()).collect();
        assert_eq!(pages, ["", "777"]);
        assert!(channels(
            &json!([{ "accountItem": null }, { "accountItem": { "isDisabled": true } }]),
            0
        )
        .is_empty());
    }

    #[tokio::test]
    async fn a_guest_gets_an_error_without_asking_google() {
        let (http, asked) = google(vec![json!({})]);
        assert!(all(&ctx("", http, "en")).await.is_err());
        assert!(asked.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn signed_requests_go_out_as_the_picked_channel() {
        let (http, asked) = google(vec![json!({}), json!({})]);
        let mut c = ctx(SIGNED, http, "en");
        c.who = Identity {
            auth_user: 1,
            page_id: "10203".into(),
            ..Default::default()
        };
        post(&c, "browse", &json!({}), 5).await.unwrap();
        let asked = asked.lock().unwrap();
        let page = asked[0].1.iter().find(|(k, _)| k == "x-goog-pageid");
        assert_eq!(page.unwrap().1, "10203");
    }
}
