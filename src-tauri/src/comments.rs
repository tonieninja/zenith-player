//! Komentarze spod filmu: dwa małe pytania jako gość, dopiero gdy ktoś otworzy kartę.

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::marks::{each, next};

#[derive(Serialize, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    id: String,
    author: String,
    avatar: String,
    text: String,
    when: String,
    likes: String,
    replies: String,
    /// Pytanie o odpowiedzi; puste, gdy ich nie ma.
    thread: Option<String>,
    pinned: bool,
    by_creator: bool,
}

#[derive(Serialize, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    count: Option<String>,
    /// Pytania o kolejność: najpopularniejsze, najnowsze.
    sorts: Vec<String>,
    comments: Vec<Comment>,
    next: Option<String>,
    /// Zdanie YouTube, gdy komentarzy nie ma, np. autor je wyłączył.
    note: Option<String>,
}

const SECTION: &str = "contents.twoColumnWatchNextResults.results.results.contents";
const TOKEN: &str = "continuationEndpoint.continuationCommand.token";
const ENTITY: &str = "frameworkUpdates.entityBatchUpdate.mutations";

fn first_mask() -> String {
    let s = format!("{SECTION}.itemSectionRenderer");
    format!("{s}.contents.continuationItemRenderer.{TOKEN},{s}.contents.messageRenderer.text,{s}.sectionIdentifier")
}

fn page_mask() -> String {
    let mut out = Vec::new();
    for c in [
        "reloadContinuationItemsCommand",
        "appendContinuationItemsAction",
    ] {
        for f in [
            "commentsHeaderRenderer.countText",
            "commentsHeaderRenderer.sortMenu.sortFilterSubMenuRenderer.subMenuItems.serviceEndpoint.continuationCommand.token",
            "commentThreadRenderer.commentViewModel.commentViewModel.commentKey",
            "commentThreadRenderer.commentViewModel.commentViewModel.pinnedText",
            "commentThreadRenderer.replies.commentRepliesRenderer.contents.continuationItemRenderer.continuationEndpoint.continuationCommand.token",
            "commentViewModel.commentKey",
            "continuationItemRenderer.continuationEndpoint.continuationCommand.token",
            "continuationItemRenderer.button.buttonRenderer.command.continuationCommand.token",
            "messageRenderer.text",
        ] {
            out.push(format!("onResponseReceivedEndpoints.{c}.continuationItems.{f}"));
        }
    }
    for f in [
        "key",
        "properties.content.content",
        "properties.publishedTime",
        "author.displayName",
        "author.avatarThumbnailUrl",
        "author.isCreator",
        "toolbar.likeCountNotliked",
        "toolbar.replyCount",
    ] {
        out.push(format!("{ENTITY}.payload.commentEntityPayload.{f}"));
    }
    out.join(",")
}

fn text(v: &Value, path: &str) -> String {
    let path = format!("/{}", path.replace('.', "/"));
    v.pointer(&path)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn runs(v: &Value) -> Option<String> {
    let s = match v["simpleText"].as_str() {
        Some(s) => s.to_string(),
        // odnośnik „Więcej informacji” bez adresu byłby pustym zdaniem
        None => each(v, "runs")
            .filter(|r| r.get("navigationEndpoint").is_none())
            .filter_map(|r| r["text"].as_str())
            .collect(),
    };
    (!s.trim().is_empty()).then(|| s.trim().to_string())
}

fn token(item: &Value) -> Option<String> {
    let c = &item["continuationItemRenderer"];
    c.pointer("/continuationEndpoint/continuationCommand/token")
        .or_else(|| c.pointer("/button/buttonRenderer/command/continuationCommand/token"))?
        .as_str()
        .map(String::from)
}

/// Pytanie o komentarze albo powód, dla którego ich nie ma.
fn section(data: &Value) -> Result<String, Option<String>> {
    let items = || each(data, SECTION).flat_map(|s| each(s, "itemSectionRenderer.contents"));
    let comments = each(data, SECTION)
        .filter(|s| s["itemSectionRenderer"]["sectionIdentifier"] == "comment-item-section")
        .flat_map(|s| each(s, "itemSectionRenderer.contents"))
        .find_map(token);
    comments.ok_or_else(|| items().find_map(|i| runs(&i["messageRenderer"]["text"])))
}

fn parse(data: &Value) -> Page {
    let mut known: HashMap<&str, &Value> = each(data, ENTITY)
        .filter_map(|m| m.pointer("/payload/commentEntityPayload"))
        .filter_map(|p| Some((p["key"].as_str()?, p)))
        .collect();
    let mut comment = |view: &Value, replies: &Value| {
        let p = known.remove(view["commentKey"].as_str()?)?;
        Some(Comment {
            id: text(p, "key"),
            author: text(p, "author.displayName"),
            avatar: text(p, "author.avatarThumbnailUrl"),
            text: text(p, "properties.content.content"),
            when: text(p, "properties.publishedTime"),
            likes: text(p, "toolbar.likeCountNotliked"),
            replies: text(p, "toolbar.replyCount"),
            thread: each(replies, "commentRepliesRenderer.contents").find_map(token),
            pinned: view.get("pinnedText").is_some(),
            by_creator: p["author"]["isCreator"] == true,
        })
    };
    let mut out = Page::default();
    for item in each(data, "onResponseReceivedEndpoints").flat_map(|e| {
        each(e, "reloadContinuationItemsCommand.continuationItems")
            .chain(each(e, "appendContinuationItemsAction.continuationItems"))
    }) {
        if let Some(h) = item.get("commentsHeaderRenderer") {
            out.count = runs(&h["countText"]);
            out.sorts = each(h, "sortMenu.sortFilterSubMenuRenderer.subMenuItems")
                .map(|i| text(i, "serviceEndpoint.continuationCommand.token"))
                .filter(|t| !t.is_empty())
                .collect();
        } else if let Some(t) = item.get("commentThreadRenderer") {
            let view = &t["commentViewModel"]["commentViewModel"];
            out.comments.extend(comment(view, &t["replies"]));
        } else if let Some(view) = item.get("commentViewModel") {
            out.comments.extend(comment(view, &Value::Null));
        } else if let Some(m) = item.get("messageRenderer") {
            out.note = runs(&m["text"]);
        } else if let Some(t) = token(item) {
            out.next = Some(t);
        }
    }
    out
}

/// Komentarze dla okna natywnego, w jego języku; kształt taki sam, jaki dostaje JS.
pub async fn comments_native(
    video_id: String,
    token: Option<String>,
) -> Result<serde_json::Value, String> {
    let page = track_comments(video_id, token, crate::innertube::native_lang()).await?;
    serde_json::to_value(page).map_err(|e| e.to_string())
}

/// Pierwsza strona komentarzy utworu albo ta, na którą wskazuje `token` z poprzedniej odpowiedzi.
#[tauri::command]
pub async fn track_comments(
    video_id: String,
    token: Option<String>,
    lang: String,
) -> Result<Page, String> {
    crate::stream::validate_video_id(&video_id)?;
    let token = match token {
        Some(t) if t.len() > 4096 => return Err("bad token".into()),
        Some(t) => t,
        None => {
            let data = next(json!({ "videoId": video_id }), &lang, &first_mask()).await?;
            match section(&data) {
                Ok(t) => t,
                Err(note) => {
                    return Ok(Page {
                        note,
                        ..Page::default()
                    })
                }
            }
        }
    };
    let data = next(json!({ "continuation": token }), &lang, &page_mask()).await?;
    Ok(parse(&data))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(key: &str, text: &str, replies: &str) -> Value {
        json!({ "payload": { "commentEntityPayload": {
            "key": key,
            "properties": { "content": { "content": text }, "publishedTime": "2 lata temu" },
            "author": { "displayName": "@kto", "avatarThumbnailUrl": "https://yt3.ggpht.com/a", "isCreator": key == "a" },
            "toolbar": { "likeCountNotliked": "76 tys.", "replyCount": replies }
        } } })
    }

    fn ask(t: &str) -> Value {
        json!({ "continuationEndpoint": { "continuationCommand": { "token": t } } })
    }

    #[test]
    fn reads_the_first_page_in_the_order_of_threads() {
        let sort =
            |t: &str| json!({ "serviceEndpoint": { "continuationCommand": { "token": t } } });
        let data = json!({
            "onResponseReceivedEndpoints": [
                { "reloadContinuationItemsCommand": { "continuationItems": [{ "commentsHeaderRenderer": {
                    "countText": { "runs": [{ "text": "185" }, { "text": " komentarzy" }] },
                    "sortMenu": { "sortFilterSubMenuRenderer": { "subMenuItems": [sort("top"), sort("new")] } }
                } }] } },
                { "reloadContinuationItemsCommand": { "continuationItems": [
                    { "commentThreadRenderer": {
                        "commentViewModel": { "commentViewModel": { "commentKey": "b", "pinnedText": "Przypięty" } },
                        "replies": { "commentRepliesRenderer": { "contents": [{ "continuationItemRenderer": ask("odp") }] } }
                    } },
                    { "commentThreadRenderer": { "commentViewModel": { "commentViewModel": { "commentKey": "a" } } } },
                    { "commentThreadRenderer": { "commentViewModel": { "commentViewModel": { "commentKey": "brak" } } } },
                    { "continuationItemRenderer": ask("dalej") }
                ] } }
            ],
            "frameworkUpdates": { "entityBatchUpdate": { "mutations": [entity("a", "pierwszy", ""), {}, entity("b", "drugi", "3")] } }
        });
        let page = parse(&data);
        assert_eq!(page.count.as_deref(), Some("185 komentarzy"));
        assert_eq!(page.sorts, ["top", "new"]);
        assert_eq!(page.next.as_deref(), Some("dalej"));
        let got: Vec<_> = page
            .comments
            .iter()
            .map(|c| (c.text.as_str(), c.thread.as_deref(), c.pinned, c.by_creator))
            .collect();
        assert_eq!(
            got,
            [
                ("drugi", Some("odp"), true, false),
                ("pierwszy", None, false, true)
            ]
        );
    }

    #[test]
    fn replies_come_without_a_thread_and_their_next_page_from_a_button() {
        let data = json!({
            "onResponseReceivedEndpoints": [{ "appendContinuationItemsAction": { "continuationItems": [
                { "commentViewModel": { "commentKey": "a" } },
                { "continuationItemRenderer": { "button": { "buttonRenderer": { "command": { "continuationCommand": { "token": "więcej" } } } } } }
            ] } }],
            "frameworkUpdates": { "entityBatchUpdate": { "mutations": [entity("a", "odpowiedź", "")] } }
        });
        let page = parse(&data);
        assert_eq!(
            (page.comments.len(), page.next.as_deref()),
            (1, Some("więcej"))
        );
    }

    #[test]
    fn says_why_there_are_no_comments() {
        let page = |items: Value| json!({ "contents": { "twoColumnWatchNextResults": { "results": { "results": { "contents": items } } } } });
        let off = page(
            json!([{ "itemSectionRenderer": { "contents": [{ "messageRenderer": {
            "text": { "runs": [{ "text": "Komentarze są wyłączone. " }, { "text": "Więcej informacji", "navigationEndpoint": {} }] }
        } }] } }]),
        );
        assert_eq!(section(&off), Err(Some("Komentarze są wyłączone.".into())));
        assert_eq!(section(&page(json!([]))), Err(None));
        let on = page(json!([
            { "itemSectionRenderer": { "sectionIdentifier": "inne", "contents": [{ "continuationItemRenderer": ask("zły") }] } },
            { "itemSectionRenderer": { "sectionIdentifier": "comment-item-section", "contents": [{ "continuationItemRenderer": ask("dobry") }] } }
        ]));
        assert_eq!(section(&on), Ok("dobry".into()));
    }

    #[tokio::test]
    #[ignore = "prawdziwy YouTube"]
    async fn real_comments() {
        let first = track_comments("dQw4w9WgXcQ".into(), None, "pl".into())
            .await
            .unwrap();
        assert_eq!((first.comments.len(), first.sorts.len()), (20, 2));
        let more = track_comments("dQw4w9WgXcQ".into(), first.next, "pl".into())
            .await
            .unwrap();
        assert!(more.comments.len() > 10 && more.next.is_some());
        let t = first.comments.iter().find_map(|c| c.thread.clone());
        let replies = track_comments("dQw4w9WgXcQ".into(), t, "pl".into())
            .await
            .unwrap();
        assert!(!replies.comments.is_empty());
    }
}
