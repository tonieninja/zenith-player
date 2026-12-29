use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use super::parse::*;
use super::*;
use crate::lyrics::http::fake::{self, Req};

// prawdziwe odpowiedzi YTM przycięte do kilku pozycji na półkę
const ARTIST: &str = include_str!("fixtures/artist_daft_punk.json");
const HOME: &str = include_str!("fixtures/home_feed.json");
const SONG_RADIO: &str = include_str!("fixtures/next_song_radio.json");
const TUNED_RADIO: &str = include_str!("fixtures/next_radio_tuned.json");
const SEARCH: &str = include_str!("fixtures/search_languages.json");

#[path = "native_tests.rs"]
mod native_pages;

pub const SIGNED: &str =
    "SAPISID=x; __Secure-1PSID=y1; __Secure-3PSID=y; __Secure-1PAPISID=one; __Secure-3PAPISID=three";

fn load(raw: &str) -> Value {
    let body = raw.to_string();
    parse_json(&Reply { status: 200, body }).unwrap()
}

#[test]
fn unread_fields_are_skipped_and_the_rest_stays_as_it_was() {
    let raw = r#"{"a":[1,-2,1.5,true,null,"\u0105"],"trackingParams":{"x":[1]},
        "b":{"queueAddEndpoint":{"videoId":"no"},"videoId":"yes"}}"#;
    let kept = json!({ "a": [1, -2, 1.5, true, null, "ą"], "b": { "videoId": "yes" } });
    assert_eq!(load(raw), kept);
    let full: Value = serde_json::from_str(HOME).unwrap();
    assert_eq!(
        json!(parse_shelves(&load(HOME), &l())),
        json!(parse_shelves(&full, &l()))
    );
    let body = "{} x".to_string();
    assert!(parse_json(&Reply { status: 200, body }).is_err());
}

fn l() -> Labels {
    Labels {
        unknown_track: "Unknown".into(),
        various_artists: "Various".into(),
        section_title: "Section".into(),
        search_results: "Results".into(),
    }
}

fn section<'a>(sections: &'a [Section], title: &str) -> &'a Section {
    sections
        .iter()
        .find(|s| s.title == title)
        .unwrap_or_else(|| panic!("no section {title}"))
}

fn ids(items: &[Track]) -> Vec<&str> {
    items.iter().map(|t| t.id.as_str()).collect()
}

fn text(t: &str) -> Value {
    json!({ "runs": [{ "text": t }] })
}

fn row(video_id: &str, title: &str, sub: &[&str]) -> Value {
    let runs: Vec<Value> = sub.iter().map(|s| json!({ "text": s })).collect();
    json!({ "musicResponsiveListItemRenderer": {
        "playlistItemData": { "videoId": video_id },
        "flexColumns": [
            { "musicResponsiveListItemFlexColumnRenderer": { "text": text(title) } },
            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": runs } } },
        ],
    }})
}

fn item(video_id: &str, title: &str) -> Value {
    row(video_id, title, &["Artist"])
}

fn browse_ep(id: &str, page_type: &str) -> Value {
    json!({ "browseEndpoint": {
        "browseId": id,
        "browseEndpointContextSupportedConfigs": {
            "browseEndpointContextMusicConfig": { "pageType": page_type }
        },
    }})
}

fn list_page(contents: Value) -> Value {
    json!({ "contents": { "sectionListRenderer": { "contents": contents } } })
}

fn playlist_page_of(own: Vec<Value>, suggestions: Vec<Value>) -> Value {
    let mut contents = Vec::new();
    if !own.is_empty() {
        contents.push(json!({ "musicPlaylistShelfRenderer": { "contents": own } }));
    }
    if !suggestions.is_empty() {
        contents.push(json!({ "musicShelfRenderer": { "contents": suggestions } }));
    }
    json!({ "contents": { "twoColumnBrowseResultsRenderer": {
        "secondaryContents": { "sectionListRenderer": { "contents": contents } }
    }}})
}

fn cont_item(token: &str) -> Value {
    json!({ "continuationItemRenderer": {
        "continuationEndpoint": { "continuationCommand": { "token": token } }
    }})
}

fn logged_in(flag: &str) -> Value {
    json!({ "serviceTrackingParams": [
        { "service": "GFEEDBACK", "params": [{ "key": "logged_in", "value": flag }] }
    ]})
}

struct Sent {
    url: String,
    body: Value,
    headers: Vec<(String, String)>,
}

impl Sent {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

type Log = Arc<Mutex<Vec<Sent>>>;

/// Udawany YouTube Music, który zapisuje adres, treść i nagłówki każdego zapytania.
fn server(f: impl Fn(&str, &Value) -> fake::Out + Send + Sync + 'static) -> (Http, Log) {
    let log = Log::default();
    let seen = log.clone();
    let (http, _) = fake::serve(move |r: &Req| {
        let body = r
            .body
            .as_deref()
            .and_then(|b| serde_json::from_str(b).ok())
            .unwrap_or(Value::Null);
        let out = f(&r.url, &body);
        seen.lock().unwrap().push(Sent {
            url: r.url.clone(),
            body,
            headers: r.headers.clone(),
        });
        out
    });
    (http, log)
}

pub fn ctx(cookie: &str, http: Http, lang: &str) -> Ctx {
    Ctx {
        http,
        lang: Lang::of(lang),
        cookie: cookie.into(),
        client_version: "1.20261204.01.00".into(),
        api_key: "KEY".into(),
        who: Identity::default(),
    }
}

fn answering(body: Value) -> (Http, Log) {
    server(move |_, _| fake::json(200, body.clone()))
}

#[test]
fn artist_header_reads_name_counts_banner_and_play_endpoints() {
    let h = artist_header(&load(ARTIST)).unwrap();
    assert_eq!(h.name, "Daft Punk");
    assert_eq!(h.subscribers, "7.22M");
    assert_eq!(h.listeners, "65.2M monthly audience");
    assert!(!h.description.is_empty());
    assert_eq!(
        h.songs_id.as_deref(),
        Some("VLOLAK5uy_lNVBcjNtiCwq-n95uoxJ-Gd4vsfMkyZNs")
    );
    assert_eq!(h.songs_title, "Top songs");
    assert!(h.radio_id.unwrap().starts_with("RDEM"));
    assert!(h.shuffle_id.unwrap().starts_with("RDAO"));
    assert!(h.banner.starts_with("https://"));
    assert!(h.banner.contains("=w1080-h450"));
    assert!(h.channel_id.unwrap().starts_with("UC"));
    assert!(!h.subscribed);
}

#[test]
fn page_library_knows_what_to_save_and_whether_it_is_saved() {
    let page = |buttons: Value| json!({ "x": { "musicResponsiveHeaderRenderer": { "buttons": buttons } } });
    let play = |nav: Value| json!({ "musicPlayButtonRenderer": { "playNavigationEndpoint": nav } });
    let mark = |on: bool, click: &str| {
        json!({ "toggleButtonRenderer": {
            "isToggled": on,
            "defaultIcon": { "iconType": "BOOKMARK_BORDER" },
            "defaultServiceEndpoint": { "likeEndpoint": { "status": click } },
        } })
    };
    let id = |s: &str| Some(s.to_string());
    let album = play(json!({ "watchPlaylistEndpoint": { "playlistId": "OLAK5uy_a" } }));
    assert_eq!(
        page_library(&page(json!([mark(false, "LIKE"), album])), "MPREb_a"),
        (id("OLAK5uy_a"), Some(false))
    );
    let list = play(json!({ "watchEndpoint": { "playlistId": "PLx" } }));
    for saved in [mark(true, "LIKE"), mark(false, "INDIFFERENT")] {
        assert_eq!(
            page_library(&page(json!([list, saved])), "VLPLx"),
            (id("PLx"), Some(true))
        );
    }
    // własna playlista nie ma zakładki, a podcast listy przy „Odtwórz”
    assert_eq!(
        page_library(&page(json!([])), "VLPLmine"),
        (id("PLmine"), None)
    );
    assert_eq!(
        page_library(&page(json!([])), "MPSPPLcast"),
        (id("PLcast"), None)
    );
    assert_eq!(page_library(&page(json!([])), "MPREb_a"), (None, None));
}

#[test]
fn artist_banner_is_the_widest_one_up_to_1920_px() {
    let mut page = load(ARTIST);
    let thumbs: Vec<Value> = [2880, 540, 1920, 1440]
        .iter()
        .map(|w| json!({ "url": format!("https://x/=w{w}"), "width": w }))
        .collect();
    page["header"]["musicImmersiveHeaderRenderer"]["thumbnail"]["musicThumbnailRenderer"]
        ["thumbnail"]["thumbnails"] = json!(thumbs);
    assert_eq!(artist_header(&page).unwrap().banner, "https://x/=w1920");
}

#[test]
fn artist_header_is_none_without_one() {
    assert!(artist_header(&json!({ "header": {} })).is_none());
    assert!(artist_header(&Value::Null).is_none());
}

#[test]
fn artist_has_no_songs_list_without_a_show_all_link() {
    let mut page = load(ARTIST);
    let shelf = &mut page["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]
        ["tabRenderer"]["content"]["sectionListRenderer"]["contents"][0]["musicShelfRenderer"];
    shelf.as_object_mut().unwrap().remove("bottomEndpoint");
    shelf["title"]["runs"][0]
        .as_object_mut()
        .unwrap()
        .remove("navigationEndpoint");
    assert_eq!(artist_header(&page).unwrap().songs_id, None);
}

#[test]
fn artist_top_songs_keep_the_header_title_and_their_artist_and_album_ids() {
    let page = load(ARTIST);
    let h = artist_header(&page).unwrap();
    let sections = parse_shelves(&page, &l());
    assert!(sections.len() > 1);
    let top = section(&sections, &h.songs_title);
    assert_eq!(top.items.len(), 5);
    assert!(top.items.iter().all(|t| t.kind == "track"));
    let first = &top.items[0];
    assert!(first.artist.contains("Daft Punk"));
    assert!(first.artist_id.as_deref().unwrap().starts_with("UC"));
    assert!(first.album_id.as_deref().unwrap().starts_with("MPRE"));
    assert!(first.album.as_deref().is_some_and(|a| !a.is_empty()));
}

#[test]
fn home_page_has_quick_picks_straplines_chips_and_a_next_page() {
    let fx = load(HOME);
    let page = &fx["pl"][0];
    let sections = parse_shelves(page, &l());
    let quick = section(&sections, "Składanki na bazie utworu");
    assert!(quick.items.iter().any(|t| t.kind == "track"));
    let rest: Vec<&Section> = sections.iter().filter(|s| s.title != quick.title).collect();
    assert_eq!(rest[0].title, "Muzyka na imprezę");
    assert_eq!(
        rest[0].strapline.as_deref(),
        Some("IT'S THAT TIME OF THE WEEK")
    );
    assert!(continuation_token(page).is_some());
    let chips = home_chips(page);
    assert!(chips
        .iter()
        .any(|c| c.title == "Relaks" && !c.params.is_empty()));
    assert!(chips.iter().any(|c| c.title == "Podcasty"));
}

#[test]
fn home_continuations_bring_new_releases_and_the_last_one_has_no_token() {
    let fx = load(HOME);
    let second = parse_shelves(&fx["pl"][1], &l());
    let releases = section(&second, "Nowości");
    assert_eq!(
        releases.more.as_ref().unwrap().browse_id,
        "FEmusic_new_releases_albums"
    );
    assert!(continuation_token(&fx["pl"][1]).is_some());
    assert!(!parse_shelves(&fx["pl"][2], &l()).is_empty());
    assert!(continuation_token(&fx["pl"][2]).is_none());
}

#[test]
fn english_quick_picks_come_with_the_continuation_page() {
    let fx = load(HOME);
    let first = parse_shelves(&fx["en"][0], &l());
    assert!(first.iter().all(|s| s.title != "Quick picks"));
    let next = parse_shelves(&fx["en"][1], &l());
    assert!(section(&next, "Quick picks")
        .items
        .iter()
        .any(|t| t.kind == "track"));
    assert!(home_chips(&fx["en"][0]).len() > 5);
}

#[test]
fn podcast_chip_episodes_carry_the_show_name() {
    let s = parse_shelves(&load(HOME)["podcasts"], &l());
    assert_eq!(s[0].title, "History");
    let ep = &s[0].items[0];
    assert_eq!((ep.kind, ep.artist.as_str()), ("track", "Scandalous Women"));
    assert!(is_video_id(&ep.id));
    assert!(ep.show.as_deref().unwrap().starts_with("MPSP"));
}

#[test]
fn an_episode_keeps_its_show_date_and_length_apart() {
    let show = json!({ "text": "The Show", "navigationEndpoint": { "browseEndpoint": { "browseId": "MPSPPLshow" } } });
    let watch = json!({ "watchEndpoint": { "videoId": "eeeeeeeeeee", "watchEndpointMusicSupportedConfigs": {
        "watchEndpointMusicConfig": { "musicVideoType": "MUSIC_VIDEO_TYPE_PODCAST_EPISODE" } } } });
    let dot = json!({ "text": " • " });
    let found = json!({ "musicResponsiveListItemRenderer": {
        "playlistItemData": { "videoId": "eeeeeeeeeee" },
        "overlay": { "musicItemThumbnailOverlayRenderer": { "content": { "musicPlayButtonRenderer": { "playNavigationEndpoint": watch } } } },
        "flexColumns": [
            { "musicResponsiveListItemFlexColumnRenderer": { "text": text("Episode 1") } },
            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Episode" }, dot, { "text": "Dec 1" }, dot, show] } } },
        ],
    }});
    let on_page = json!({ "musicMultiRowListItemRenderer": {
        "title": text("Episode 1"),
        "onTap": watch,
        "subtitle": { "runs": [{ "text": "1.1M views" }, dot, { "text": "Dec 1" }] },
        "playbackProgress": { "musicPlaybackProgressRenderer": { "durationText": { "runs": [dot, { "text": "3 hr 40 min" }] } } },
    }});
    let queued = json!({ "playlistPanelVideoRenderer": {
        "videoId": "eeeeeeeeeee", "title": text("Episode 1"),
        "navigationEndpoint": watch, "longBylineText": { "runs": [show] },
    }});
    let got = |row: &Value| {
        let t = extract_all_tracks(row, &l()).remove(0);
        (t.artist, t.show, t.note)
    };
    let want = |artist: &str, show: &str, note: Option<&str>| {
        (artist.into(), Some(show.into()), note.map(String::from))
    };
    assert_eq!(got(&found), want("The Show", "MPSPPLshow", Some("Dec 1")));
    assert_eq!(
        got(&on_page),
        want(&l().various_artists, "", Some("Dec 1 • 3 hr 40 min"))
    );
    assert_eq!(got(&queued), want("The Show", "MPSPPLshow", None));
}

#[test]
fn credits_keep_every_name_under_its_heading() {
    let part = |title: &str, names: Value| {
        json!({ "dismissableDialogContentSectionRenderer": {
            "title": { "runs": [{ "text": title }] }, "subtitle": { "runs": names } } })
    };
    let page = json!({ "onResponseReceivedActions": [{ "openPopupAction": { "popup": {
        "dismissableDialogRenderer": { "title": "Song credits", "sections": [
            part("Written by", json!([{ "text": "Ann" }, { "text": "\n" }, { "text": "Bob \"B\"" }])),
            part("Produced by", json!([])),
        ] } } } }] });
    assert_eq!(
        serde_json::to_value(song_credits(&page)).unwrap(),
        json!([{ "title": "Written by", "names": ["Ann", "Bob \"B\""] }])
    );
    assert!(song_credits(&json!({})).is_empty());
}

#[test]
fn the_taste_page_lists_artists_with_their_form_values() {
    let item = |name: &str| {
        json!({ "tastebuilderItemRenderer": {
            "title": { "runs": [{ "text": name }] },
            "thumbnailRenderer": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
                { "url": "s", "width": 60, "height": 60 }, { "url": "b", "width": 226, "height": 226 }
            ] } } },
            "selectionFormValue": format!("s-{name}"), "impressionFormValue": format!("i-{name}"),
        } })
    };
    let list = |items: Value| json!({ "tastebuilderItemListRenderer": { "contents": items } });
    let page = json!({ "contents": { "tastebuilderRenderer": { "contents": [
        list(json!([item("A"), {}])), list(json!([item("B")]))
    ] } } });
    let got = serde_json::to_value(taste_picks(&page)).unwrap();
    assert_eq!(
        got[0],
        json!({ "name": "A", "cover": "b", "selection": "s-A", "impression": "i-A" })
    );
    assert_eq!(
        (got.as_array().unwrap().len(), &got[1]["name"]),
        (2, &json!("B"))
    );
}

#[test]
fn an_episode_description_gets_its_full_links_back() {
    let link = json!({ "text": "https://example.com/very-long…", "navigationEndpoint": {
        "urlEndpoint": { "url": "https://example.com/very-long-address" } } });
    let page = json!({ "contents": { "twoColumnBrowseResultsRenderer": { "secondaryContents": {
        "sectionListRenderer": { "contents": [{ "musicDescriptionShelfRenderer": {
            "description": { "runs": [{ "text": "Notes: " }, link, { "text": "\n0:00 Start\n" }] },
        } }] },
    } } } });
    assert_eq!(
        episode_about(&page),
        "Notes: https://example.com/very-long-address\n0:00 Start"
    );
    assert_eq!(episode_about(&json!({})), "");
}

#[test]
fn mood_page_grid_keeps_its_title_and_wraps() {
    let s = parse_shelves(&load(HOME)["christmas"], &l());
    let got: Vec<(&str, Option<&str>)> = s.iter().map(|x| (x.title.as_str(), x.layout)).collect();
    assert_eq!(
        got,
        [("Spotlight", Some("grid")), ("Featured playlists", None)]
    );
    assert!(!parse_shelves(&load(HOME)["chipEnergize"], &l()).is_empty());
}

#[test]
fn mood_groups_have_names_colours_and_category_ids() {
    let groups = mood_groups(&load(HOME)["moods"]);
    let titles: Vec<&str> = groups.iter().map(|g| g.title.as_str()).collect();
    assert_eq!(titles, ["Moods & moments", "Genres"]);
    for c in groups.iter().flat_map(|g| &g.items) {
        let hex = c.color.strip_prefix('#').unwrap();
        assert!(
            hex.len() == 6
                && hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        assert!(c
            .browse_id
            .starts_with("FEmusic_moods_and_genres_category::"));
        assert_eq!(c.id, c.browse_id);
    }
}

fn card(title: &str, thumb: &str, nav: Value) -> Value {
    json!({ "musicTwoRowItemRenderer": {
        "title": text(title),
        "subtitle": text("Artist"),
        "thumbnailRenderer": { "musicThumbnailRenderer": {
            "thumbnail": { "thumbnails": [{ "url": thumb, "width": 226 }] }
        }},
        "navigationEndpoint": nav,
    }})
}

fn carousel(title: &str, contents: Vec<Value>) -> Value {
    json!({ "musicCarouselShelfRenderer": {
        "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": text(title) } },
        "contents": contents,
    }})
}

#[test]
fn mixed_shelf_items_get_their_kind_and_sized_covers() {
    let lh3 = "https://lh3.googleusercontent.com/cover=w226-h226-l90-rj";
    let watch = |id: &str| json!({ "watchEndpoint": { "videoId": id } });
    let shelf = carousel(
        "Listen again",
        vec![
            card("Song", lh3, watch("songAAAAAAA")),
            card(
                "Album",
                lh3,
                browse_ep("MPREb_album", "MUSIC_PAGE_TYPE_ALBUM"),
            ),
            card(
                "Video",
                "https://i.ytimg.com/vi/vidAAAAAAAA/hqdefault.jpg?sqp=x",
                watch("vidAAAAAAAA"),
            ),
            card(
                "Artist",
                lh3,
                browse_ep("UCartist", "MUSIC_PAGE_TYPE_ARTIST"),
            ),
            card(
                "My Mix",
                lh3,
                browse_ep("VLRDTMAK5uy_mix1", "MUSIC_PAGE_TYPE_PLAYLIST"),
            ),
        ],
    );
    let items = &parse_shelves(&shelf, &l())[0].items;
    let kinds: Vec<(&str, &str)> = items.iter().map(|t| (t.id.as_str(), t.kind)).collect();
    assert_eq!(
        kinds,
        [
            ("songAAAAAAA", "track"),
            ("MPREb_album", "album"),
            ("vidAAAAAAAA", "track"),
            ("UCartist", "artist"),
            ("VLRDTMAK5uy_mix1", "playlist"),
        ]
    );
    let song = &items[0];
    assert_eq!(
        (
            song.cover_small.as_str(),
            song.cover.as_str(),
            song.cover_large.as_str()
        ),
        (
            "https://lh3.googleusercontent.com/cover=w120-h120-l90-rj",
            "https://lh3.googleusercontent.com/cover=w226-h226-l90-rj",
            "https://lh3.googleusercontent.com/cover=w544-h544-l90-rj",
        )
    );
    assert_eq!(
        items[2].cover_small,
        "https://i.ytimg.com/vi/vidAAAAAAAA/mqdefault.jpg"
    );
    assert_eq!(
        items[2].cover,
        "https://i.ytimg.com/vi/vidAAAAAAAA/hqdefault.jpg"
    );
}

#[test]
fn covers_fall_back_to_the_video_frame_and_then_to_letters() {
    let bare = |nav: Value| {
        json!({ "musicTwoRowItemRenderer": {
            "title": text("&źrebak"), "subtitle": text("A"), "navigationEndpoint": nav
        }})
    };
    let shelf = carousel(
        "S",
        vec![
            bare(json!({ "watchEndpoint": { "videoId": "abcdefghijk" } })),
            bare(browse_ep("MPREb_x", "MUSIC_PAGE_TYPE_ALBUM")),
        ],
    );
    let items = &parse_shelves(&shelf, &l())[0].items;
    assert_eq!(
        items[0].cover,
        "https://i.ytimg.com/vi/abcdefghijk/hqdefault.jpg"
    );
    assert_eq!(
        items[0].cover_small,
        "https://i.ytimg.com/vi/abcdefghijk/mqdefault.jpg"
    );
    assert_eq!(
        items[1].cover,
        "data:image/svg+xml;charset=utf-8,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%20100%20100%22%3E%3Crect%20width%3D%22100%22%20height%3D%22100%22%20fill%3D%22%231a1a2e%22%2F%3E%3Ctext%20x%3D%2250%22%20y%3D%2250%22%20dy%3D%22.35em%22%20text-anchor%3D%22middle%22%20font-family%3D%22Segoe%20UI%2CArial%2Csans-serif%22%20font-size%3D%2240%22%20font-weight%3D%22700%22%20fill%3D%22%23ffffff%22%3E%26amp%3B%C5%B9%3C%2Ftext%3E%3C%2Fsvg%3E"
    );
    assert_eq!(items[1].cover, items[1].cover_large);
}

#[test]
fn clock_durations_and_created_playlist_ids() {
    assert_eq!(clock_duration("6:09"), Some(369.0));
    assert_eq!(clock_duration("1:02:03"), Some(3723.0));
    assert_eq!(clock_duration("2013"), None);
    assert_eq!(
        created_playlist_id(&json!({ "playlistId": "VLPLmine" })).as_deref(),
        Some("PLmine")
    );
    assert_eq!(
        created_playlist_id(&json!({ "actions": [{ "playlistId": "PLnested" }] })).as_deref(),
        Some("PLnested")
    );
    assert_eq!(
        created_playlist_id(&json!({ "status": "STATUS_SUCCEEDED" })),
        None
    );
}

#[test]
fn feed_items_open_the_page_their_row_points_at() {
    let r = |v: Option<&str>, b: Option<&str>, page: &str, sub: &str, primary: Option<bool>| {
        resolve_feed_item(v, b, page, sub, primary).map(|(id, kind)| (id, kind.to_string()))
    };
    let is = |id: &str, kind: &str| Some((id.to_string(), kind.to_string()));
    let ch = "UC_x5XG1OV2P6uZZ5FSM9Ttw";
    let artist_page = "MUSIC_PAGE_TYPE_ARTIST";
    let album_page = "MUSIC_PAGE_TYPE_ALBUM";
    assert_eq!(
        r(
            Some("a5uQMwRMHcs"),
            Some(ch),
            artist_page,
            "Artist",
            Some(true)
        ),
        is(ch, "artist")
    );
    assert_eq!(
        r(
            Some("anHK6aMMcOM"),
            Some(ch),
            "",
            "Daft Punk • Song",
            Some(false)
        ),
        is("anHK6aMMcOM", "track")
    );
    assert_eq!(
        r(None, Some("MPREb_albumId"), album_page, "", Some(true)),
        is("MPREb_albumId", "album")
    );
    assert_eq!(
        r(
            None,
            Some("VLPLxxxx"),
            "MUSIC_PAGE_TYPE_PLAYLIST",
            "",
            Some(true)
        ),
        is("VLPLxxxx", "playlist")
    );
    let ram = Some("MPREb_ramAlbum");
    assert_eq!(
        r(
            Some("anHK6aMMcOM"),
            ram,
            album_page,
            "Daft Punk • 2013",
            Some(true)
        ),
        is("MPREb_ramAlbum", "album")
    );
    assert_eq!(
        r(Some("anHK6aMMcOM"), ram, "", "", Some(true)),
        is("MPREb_ramAlbum", "album")
    );
    assert_eq!(
        r(
            None,
            Some("MPLAUC_x5XG1OV2P6uZZ5FSM9Ttw"),
            "",
            "",
            Some(true)
        ),
        is(ch, "artist")
    );
    assert_eq!(
        r(None, Some("RDTMAK5uyEnergy"), "", "", Some(true)),
        is("RDTMAK5uyEnergy", "playlist")
    );
    assert_eq!(
        r(
            Some("anHK6aMMcOM"),
            Some("RDTMAK5uyEnergy"),
            "",
            "",
            Some(true)
        ),
        is("RDTMAK5uyEnergy", "playlist")
    );
    // MPED to odcinek podcastu, więc gra zamiast otwierać pusty album
    assert_eq!(
        r(None, Some("MPED_JTOeHJLkhM"), "", "", None),
        is("_JTOeHJLkhM", "track")
    );
    assert_eq!(
        r(Some("i_ZUw4sB7RE"), Some("MPEDi_ZUw4sB7RE"), "", "", None),
        is("i_ZUw4sB7RE", "track")
    );
    assert_eq!(
        r(None, Some("UCx"), "", "Profile", None),
        is("UCx", "profile")
    );
    assert_eq!(r(None, None, "", "", None), None);
}

#[test]
fn bylines_join_credits_and_drop_type_words_and_lengths() {
    let runs =
        |parts: &[&str]| -> Vec<Value> { parts.iter().map(|p| json!({ "text": p })).collect() };
    let credits = [
        "Daft Punk",
        ", ",
        "Pharrell Williams",
        " & ",
        "Nile Rodgers",
    ];
    let joined = "Daft Punk, Pharrell Williams & Nile Rodgers";
    assert_eq!(byline_from_runs(&runs(&credits)), joined);
    assert_eq!(byline_from_runs(&runs(&["A", " / ", "B"])), "A / B");
    assert_eq!(byline_from_runs(&runs(&["A", " و", "B"])), "A & B");
    assert_eq!(
        byline_from_runs(&runs(&["Singiel", " • ", "X", " • 2023"])),
        "X • 2023"
    );
    assert_eq!(byline_from_runs(&runs(&["Odcinek", " • ", "Pod"])), "Pod");
    // interfejs YouTube Music w innych językach daje te same wiersze z innym słowem typu
    for word in [
        "Titel",
        "Canción",
        "Titre",
        "Brano",
        "Música",
        "Vídeo",
        "Vidéo",
        "Lista de reproducción",
        "Folge",
        "Puntata",
        "Episódio",
    ] {
        assert_eq!(
            byline_from_runs(&runs(&[
                word,
                " • ",
                "Daft Punk",
                " • ",
                "TRON",
                " • ",
                "1:36"
            ])),
            "Daft Punk • TRON",
            "{word}"
        );
    }
    assert_eq!(byline_from_runs(&runs(&["AC/DC"])), "AC/DC");
    assert_eq!(byline_from_runs(&[]), "");
    let mut song = vec!["Song", " • "];
    song.extend(credits);
    song.extend([" • ", "Random Access Memories", " • ", "4:08"]);
    assert_eq!(
        byline_from_runs(&runs(&song)),
        format!("{joined} • Random Access Memories")
    );
    let bullets = [
        "Daft Punk",
        " • ",
        ", ",
        " • ",
        "Pharrell Williams",
        " • ",
        "& ",
        " • ",
        "Nile Rodgers",
    ];
    assert_eq!(byline_from_runs(&runs(&bullets)), joined);
}

#[test]
fn song_rows_keep_only_the_artist_in_the_added_languages() {
    for (kind, views) in [
        ("動画", "1.1万回視聴"),
        ("동영상", "조회수 1.1만회"),
        ("视频", "36万次观看"),
        ("影片", "觀看次數：36萬次"),
        ("Video", "144\u{a0}Tr lượt xem"),
        ("वीडियो", "3.9\u{a0}क॰ व्यू"),
        ("Video", "11\u{a0}rb x ditonton"),
        ("Видео", "11\u{a0}млн просмотров"),
        ("Відео", "1,1\u{a0}млн переглядів"),
        ("วิดีโอ", "การดู 1.1 หมื่น ครั้ง"),
        ("Video", "11\u{a0}B görüntüleme"),
        ("Video", "1,2\u{a0}mln. weergaven"),
        ("فيديو", "122\u{a0}مليون مشاهدة"),
    ] {
        let row = [kind, " • ", "Daft Punk", " • ", views, " • ", "4:09"];
        let runs: Vec<Value> = row.iter().map(|t| json!({ "text": t })).collect();
        let line = byline_from_runs(&runs);
        assert_eq!(line, "Daft Punk", "{kind} {views}");
    }
}

#[test]
fn tidy_byline_drops_play_counts_and_lengths_like_the_frontend() {
    let cases = [
        (
            "Daft Punk • , • Pharrell Williams • & • Nile Rodgers",
            "Daft Punk, Pharrell Williams & Nile Rodgers",
        ),
        ("A • / • B • Album • 2013", "A / B • Album • 2013"),
        (
            "Queen • A Night at the Opera",
            "Queen • A Night at the Opera",
        ),
        ("Justin Bieber • 1.5B plays", "Justin Bieber"),
        ("Kingfishr • 291K views", "Kingfishr"),
        ("Sanah • 1,5 mln odtworzeń", "Sanah"),
        ("Sanah • 291 tys. wyświetleń", "Sanah"),
        ("Daft Punk • 2013", "Daft Punk • 2013"),
        ("Avi, Oskar • 3M plays", "Avi, Oskar"),
        ("Daft Punk • 4:09", "Daft Punk"),
        ("Mix • 1:02:33", "Mix"),
        ("7 min 9 sec • DJ Vini", "DJ Vini"),
        ("1.5B plays • 4:09", "1.5B plays • 4:09"),
        ("Daft Punk • 65 Mio. Aufrufe", "Daft Punk"),
        ("REDEFINED TV • 369.585 Aufrufe", "REDEFINED TV"),
        ("Beyoncé • 2,7 Mrd. Wiedergaben", "Beyoncé"),
        ("The Weeknd • 1505 M de visualizaciones", "The Weeknd"),
        ("REDEFINED TV • 369 K visualizaciones", "REDEFINED TV"),
        ("Los Yakis • 18 K reproducciones", "Los Yakis"),
        ("Daft Punk • 43 M de vues", "Daft Punk"),
        ("Bouss • 900 k lectures", "Bouss"),
        ("Mariah Carey • 2,5 Md lectures", "Mariah Carey"),
        ("Daft Punk • 19 Mln di visualizzazioni", "Daft Punk"),
        ("Carla Morrison • 1,4 Mld riproduzioni", "Carla Morrison"),
        ("Daft Punk • 43 mi de visualizações", "Daft Punk"),
        ("REDEFINED TV • 369 mil visualizações", "REDEFINED TV"),
        ("Charli xcx • Tocou 601 mi vezes", "Charli xcx"),
        ("Bruno Rosa • Tocou 1,1 mi vezes", "Bruno Rosa"),
    ];
    for (raw, want) in cases {
        assert_eq!(tidy_byline(raw), want, "{raw}");
    }
}

#[tokio::test]
async fn a_history_entry_can_be_removed_and_a_refusal_is_an_error() {
    let mut row = item("aaaaaaaaaaa", "Song");
    let service = |icon: &str, token: &str| {
        json!({ "menuServiceItemRenderer": {
            "icon": { "iconType": icon },
            "serviceEndpoint": { "feedbackEndpoint": { "feedbackToken": token } },
        }})
    };
    row["musicResponsiveListItemRenderer"]["menu"]["menuRenderer"]["items"] = json!([
        service("BOOKMARK", "keep"),
        service("REMOVE_FROM_HISTORY", "gone")
    ]);
    let page = list_page(json!([{ "musicShelfRenderer": {
        "title": text("Today"),
        "contents": [row, item("bbbbbbbbbbb", "Other")],
    }}]));
    let sections = parse_shelves(&page, &l());
    let tokens: Vec<_> = sections[0]
        .items
        .iter()
        .map(|i| i.history_token.as_deref())
        .collect();
    assert_eq!(tokens, [Some("gone"), None]);

    let (http, log) = answering(json!({ "feedbackResponses": [{ "isProcessed": true }] }));
    let body = json!({ "feedbackTokens": ["gone"] });
    assert_eq!(
        action(&ctx(SIGNED, http, "en"), "feedback", body.clone()).await,
        Ok(None)
    );
    assert_eq!(
        log.lock().unwrap()[0].body["feedbackTokens"],
        json!(["gone"])
    );
    let (http, _) = answering(
        json!({ "feedbackResponses": [{ "isProcessed": true }, { "isProcessed": false }] }),
    );
    assert!(action(&ctx(SIGNED, http, "en"), "feedback", body)
        .await
        .is_err());
}

#[test]
fn play_counts_come_from_the_row_in_every_language() {
    let row = |cols: Vec<Value>| {
        json!({ "musicResponsiveListItemRenderer": {
            "playlistItemData": { "videoId": "aaaaaaaaaaa" },
            "flexColumns": cols.into_iter().map(|t| json!({
                "musicResponsiveListItemFlexColumnRenderer": { "text": t }
            })).collect::<Vec<_>>(),
        }})
    };
    let count = |r: Value| extract_all_tracks(&json!([r]), &l())[0].play_count.clone();
    for said in [
        "1.9B plays",
        "1,9\u{a0}mld\u{a0}odtworzeń",
        "85.851\u{a0}Wiedergaben",
        "1933\u{a0}M reproducciones",
        "85\u{a0}k\u{a0}lectures",
        "97\u{a0}Mln riproduzioni",
        "Tocou 1,9\u{a0}bi vezes",
        "再生回数 2.3億 回",
        "2.3億회 재생",
        "播放次数：1.3亿",
        "播放次數：2.7億",
        "1,3\u{a0}T lượt phát",
        "2.8\u{a0}क॰ बार चलाया गया",
        "10\u{a0}jt pemutaran",
        "1,3\u{a0}млрд прослушиваний",
        "116\u{a0}млн відтворень",
        "เล่น 4.1 พันล้าน ครั้ง",
        "1,1\u{a0}Mr dinlenme",
        "1,2\u{a0}mld. keer afgespeeld",
        "1.2\u{a0}مليار عملية تشغيل",
    ] {
        let album = row(vec![text("Song"), text("Daft Punk"), text(said)]);
        assert_eq!(count(album).as_deref(), Some(said));
    }
    // film ma wyświetlenia między wykonawcą a czasem
    let film = json!({ "runs": [
        { "text": "Daft Punk" }, { "text": " • " }, { "text": "888M views" }, { "text": " • " }, { "text": "4:09" }
    ]});
    assert_eq!(
        count(row(vec![text("Song"), film])).as_deref(),
        Some("888M views")
    );
    // album bez strony to sama nazwa, nawet gdy zaczyna się od liczby
    assert_eq!(
        count(row(vec![text("Song"), text("Band"), text("1989")])),
        None
    );
}

fn top_card(on_tap: Value, songs: Vec<Value>) -> Value {
    list_page(json!([{ "musicCardShelfRenderer": {
        "header": { "musicCardShelfHeaderBasicRenderer": { "title": text("Top result") } },
        "title": text("Daft Punk"),
        "subtitle": { "runs": [{ "text": "Artist" }, { "text": " • " }, { "text": "66M monthly audience" }] },
        "onTap": on_tap,
        "contents": songs,
    }}]))
}

fn all_items(data: &Value) -> Vec<Track> {
    parse_shelves(data, &l())
        .into_iter()
        .flat_map(|s| s.items)
        .collect()
}

#[test]
fn search_results_read_the_same_in_every_interface_language() {
    let by_language = load(SEARCH);
    for (lang, data) in by_language.as_object().unwrap() {
        let items = all_items(data);
        let mut rows = items.iter().map(|t| (t.kind, t.artist.as_str()));
        let mut next = || rows.next().unwrap();
        assert_eq!(next().0, "artist", "{lang}");
        assert_eq!(next(), ("track", "Daft Punk"), "{lang}");
        assert!(items[1].duration_sec.is_some_and(|s| s > 200.0), "{lang}");
        assert_eq!(next(), ("album", "Daft Punk • 2013"), "{lang}");
        assert_eq!(next(), ("track", "Daft Punk"), "{lang}");
        // w nagraniu po portugalsku nie ma utworu dwóch wykonawców
        if lang != "pt" {
            let duo = next();
            let two = [
                "Daft Punk & Paul Williams",
                "Daft Punk, Julian Casablancas & The Voidz",
            ];
            assert!(two.contains(&duo.1), "{lang}: {duo:?}");
        }
        for (kind, plain) in [
            ("track", true),
            ("playlist", true),
            ("playlist", false),
            ("artist", false),
            ("profile", false),
            ("track", false),
            ("podcast", true),
        ] {
            let (k, artist) = next();
            assert_eq!(k, kind, "{lang}");
            // licznik wyświetleń i słowo typu nie mogą udawać wykonawcy
            assert!(!plain || !artist.contains('•'), "{lang}: {artist}");
        }
        assert!(rows.next().is_none());
    }
}

#[test]
fn top_result_songs_get_the_card_artist_instead_of_their_length() {
    let card = top_card(
        browse_ep("UCdaft", "MUSIC_PAGE_TYPE_ARTIST"),
        vec![row(
            "aaaaaaaaaaa",
            "The Son of Flynn",
            &["Song", " • ", "1:36"],
        )],
    );
    let items = all_items(&card);
    let song = items.iter().find(|t| t.id == "aaaaaaaaaaa").unwrap();
    assert_eq!(song.artist, "Daft Punk");
    assert_eq!(song.duration_sec, Some(96.0));
    assert_eq!(items[0].kind, "artist");
}

#[test]
fn album_card_songs_have_no_artist_and_the_songs_filter_knows_it() {
    let card = top_card(
        browse_ep("MPREb_tron", "MUSIC_PAGE_TYPE_ALBUM"),
        vec![row(
            "aaaaaaaaaaa",
            "The Son of Flynn",
            &["Song", " • ", "1:36"],
        )],
    );
    let items = all_items(&card);
    let song = items.iter().find(|t| t.id == "aaaaaaaaaaa").unwrap();
    assert_eq!(song.artist, "");
    let sub = ["Daft Punk", " • ", "TRON", " • ", "1:36"];
    let songs = list_page(json!([{ "musicShelfRenderer": {
        "title": text("Songs"),
        "contents": [row("aaaaaaaaaaa", "The Son of Flynn", &sub)],
    }}]));
    let filtered = parse_shelves(&songs, &l());
    assert_eq!(filtered[0].title, "Songs");
    assert_eq!(filtered[0].items[0].artist, "Daft Punk • TRON");
}

fn chip(title: &str, params: Option<&str>) -> Value {
    let nav = match params {
        Some(p) => json!({ "searchEndpoint": { "query": "q", "params": p } }),
        None => json!({}),
    };
    json!({ "chipCloudChipRenderer": { "text": text(title), "navigationEndpoint": nav } })
}

#[test]
fn a_typo_brings_the_fixed_query_and_the_way_back() {
    let runs = |t: &str| json!({ "runs": [{ "text": t }] });
    let ask = |q: &str| json!({ "searchEndpoint": { "query": q } });
    let page = |r: Value| json!({ "contents": [{ "itemSectionRenderer": { "contents": [r] } }] });
    let shown = page(json!({ "showingResultsForRenderer": {
        "showingResultsFor": runs("Showing results for"),
        "correctedQueryEndpoint": ask("fixed query"),
        "searchInsteadFor": runs("Search instead for"),
        "originalQueryEndpoint": ask("fixd qery"),
    } }));
    let c = correction(&shown).unwrap();
    assert_eq!(
        (c.query.as_str(), c.original.as_str()),
        ("fixed query", "fixd qery")
    );
    let offered = page(json!({ "didYouMeanRenderer": {
        "didYouMean": runs("Did you mean"),
        "correctedQueryEndpoint": ask("fixed query"),
    } }));
    let c = correction(&offered).unwrap();
    assert!(c.original.is_empty() && c.query == "fixed query");
    assert_eq!(correction(&page(json!({}))), None);
}

#[test]
fn search_chips_keep_their_params_and_drop_clear_filters() {
    let mut data = list_page(json!([]));
    data["header"] = json!({ "chipCloudRenderer": { "chips": [
        chip("Songs", Some("P_SONGS")), chip("Albums", Some("P_ALB")), chip("", None)
    ]}});
    let got: Vec<(String, String)> = search_chips(&data)
        .into_iter()
        .map(|c| (c.title, c.params))
        .collect();
    let want = [("Songs", "P_SONGS"), ("Albums", "P_ALB")].map(|(a, b)| (a.into(), b.into()));
    assert_eq!(got, want);
    assert!(search_chips(&json!({})).is_empty());
}

#[test]
fn suggestions_split_into_bold_runs_and_quick_results() {
    let data = json!({ "contents": [
        { "searchSuggestionsSectionRenderer": { "contents": [{ "searchSuggestionRenderer": {
            "suggestion": { "runs": [{ "text": "daft", "bold": true }, { "text": " punk" }] },
            "navigationEndpoint": { "searchEndpoint": { "query": "daft punk" } },
        }}]}},
        { "searchSuggestionsSectionRenderer": { "contents": [
            row("bbbbbbbbbbb", "Get Lucky", &["Song", " • ", "Daft Punk"]),
            row("ccccccccccc", "Clair de Lune", &["Video", " • ", "71M views"])
        ]}},
    ]});
    let got = suggestions(&data, &l());
    assert_eq!(
        serde_json::to_value(&got.texts).unwrap(),
        json!([{ "query": "daft punk", "runs": [
            { "text": "daft", "bold": true }, { "text": " punk", "bold": false }
        ]}])
    );
    let artists: Vec<_> = got.items.iter().map(|i| i.artist.as_str()).collect();
    assert_eq!(ids(&got.items), ["bbbbbbbbbbb", "ccccccccccc"]);
    assert_eq!(artists, ["Daft Punk", ""]);
    assert_eq!(suggestions(&json!({}), &l()), Suggestions::default());
}

#[tokio::test]
async fn search_pages_a_filter_with_tokens_and_reads_only_the_continuation() {
    let first = list_page(json!([{ "musicShelfRenderer": {
        "contents": [item("ccccccccccc", "One")],
        "continuations": [{ "nextContinuationData": { "continuation": "TOK1" } }],
    }}]));
    // nagłówek pierwszej strony wraca w `contents`; jego wiersze nie mogą trafić drugi raz na listę
    let mut second = first.clone();
    second["continuationContents"] =
        json!({ "musicShelfContinuation": { "contents": [item("ddddddddddd", "Two")] } });
    let (http, log) = server(move |_, body| {
        let page = if body["continuation"].is_null() {
            &first
        } else {
            &second
        };
        fake::json(200, page.clone())
    });
    let c = ctx("", http, "en");
    let page = search(&c, &l(), Some("q".into()), Some("P_SONGS".into()), None)
        .await
        .unwrap();
    assert_eq!(page.next.as_deref(), Some("TOK1"));
    assert_eq!(ids(&page.sections[0].items), ["ccccccccccc"]);
    let more = search(&c, &l(), None, None, Some("TOK1".into()))
        .await
        .unwrap();
    assert_eq!(more.next, None);
    let all: Vec<Track> = more.sections.into_iter().flat_map(|s| s.items).collect();
    assert_eq!(ids(&all), ["ddddddddddd"]);
    let sent = log.lock().unwrap();
    assert!(sent[0]
        .url
        .contains("/youtubei/v1/search?prettyPrint=false&key=KEY"));
    assert_eq!(sent[0].body["query"], "q");
    assert_eq!(sent[0].body["params"], "P_SONGS");
    assert_eq!(sent[1].body["continuation"], "TOK1");
    assert!(sent[1].body.get("query").is_none());
}

#[tokio::test]
async fn search_fails_loudly_on_a_rate_limit_and_on_an_api_error() {
    let (http, log) = server(|_, _| fake::reply(429, ""));
    let c = ctx("", http, "en");
    let err = search(&c, &l(), Some("Hello Adele".into()), None, None)
        .await
        .unwrap_err();
    assert_eq!(err, "search HTTP 429");
    assert_eq!(log.lock().unwrap().len(), 1);
    let (http, _) = answering(json!({ "error": { "message": "bad" } }));
    let err = search(&ctx("", http, "en"), &l(), Some("x".into()), None, None)
        .await
        .unwrap_err();
    assert_eq!(err, "search: bad");
}

#[test]
fn radio_chips_have_labels_selection_and_tuned_endpoints() {
    let chips = radio_chips(&load(SONG_RADIO));
    let labels: Vec<&str> = chips.iter().take(4).map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["All", "Popular", "Discover", "Deep cuts"]);
    let selected: Vec<&str> = chips
        .iter()
        .filter(|c| c.selected)
        .map(|c| c.label.as_str())
        .collect();
    assert_eq!(selected, ["All"]);
    assert_eq!(chips[0].playlist_id, "RDAMVM5NV6Rdv1a3I");
    assert_eq!(chips[1].playlist_id, "RDATpYv5NV6Rdv1a3I");
    assert!(chips.iter().all(|c| !c.params.is_empty()));
    assert!(radio_chips(&load(TUNED_RADIO)).is_empty());
    assert!(radio_chips(&json!({ "contents": {} })).is_empty());
    assert!(radio_chips(&Value::Null).is_empty());
}

#[tokio::test]
async fn radio_queue_sends_the_tune_and_reads_tracks_and_chips() {
    let (http, log) = answering(load(SONG_RADIO));
    let c = ctx("", http, "pl");
    let seed = Some("5NV6Rdv1a3I".to_string());
    let q = next_queue(
        &c,
        &l(),
        seed.clone(),
        "RDEMni3jl65KF37F9JYsJM8DGg".into(),
        Some("wAEB".into()),
    )
    .await
    .unwrap();
    assert_eq!(q.chips.len(), 13);
    assert!(!q.tracks.is_empty());
    let body = log.lock().unwrap()[0].body.clone();
    assert_eq!(body["videoId"], "5NV6Rdv1a3I");
    assert_eq!(body["playlistId"], "RDEMni3jl65KF37F9JYsJM8DGg");
    assert_eq!(body["params"], "wAEB");
    assert_eq!(body["enablePersistentPlaylistPanel"], true);
    assert_eq!(body["isAudioOnly"], true);
    assert_eq!(body["context"]["client"]["hl"], "pl");

    let popular = radio_chips(&load(SONG_RADIO)).remove(1);
    let (http, log) = answering(load(TUNED_RADIO));
    let c = ctx("", http, "en");
    let tune = Some(popular.params.clone());
    let q = next_queue(&c, &l(), seed, popular.playlist_id.clone(), tune)
        .await
        .unwrap();
    assert!(!q.tracks.is_empty());
    assert_eq!(log.lock().unwrap()[0].body["params"], json!(popular.params));
}

#[test]
fn a_radio_started_from_a_song_has_no_videos_in_it() {
    let item = |id: &str, kind: &str| {
        json!({ "playlistPanelVideoRenderer": { "videoId": id, "title": text(id),
            "navigationEndpoint": { "watchEndpoint": { "watchEndpointMusicSupportedConfigs": {
                "watchEndpointMusicConfig": { "musicVideoType": kind } } } } } })
    };
    let radio = |seed: &str| {
        let list = json!([
            item("aaaaaaaaaaa", "MUSIC_VIDEO_TYPE_ATV"),
            item("bbbbbbbbbbb", "MUSIC_VIDEO_TYPE_OMV"),
            item("ccccccccccc", "MUSIC_VIDEO_TYPE_ATV"),
            item("ddddddddddd", "MUSIC_VIDEO_TYPE_UGC"),
            item("eeeeeeeeeee", "MUSIC_VIDEO_TYPE_PODCAST_EPISODE"),
        ]);
        let found = like_seed(extract_all_tracks(&list, &l()), seed);
        found
            .iter()
            .map(|t| t.id[..1].to_string())
            .collect::<String>()
    };
    assert_eq!(radio("aaaaaaaaaaa"), "ac");
    assert_eq!(radio("bbbbbbbbbbb"), "abcde");
}

#[tokio::test]
async fn radio_queue_errors_when_youtube_refuses_or_there_is_no_network() {
    // pusta kolejka przy 429 wyglądałaby jak radio bez utworów i silnik bez okna przestałby grać na dobre
    for status in [429, 401, 500] {
        let (http, _) = server(move |_, _| fake::reply(status, ""));
        let res = next_queue(&ctx("", http, "en"), &l(), None, "RDx".into(), None).await;
        assert_eq!(res.err(), Some(format!("next: HTTP {status}")));
    }
    let (http, _) = server(|_, _| (0, Err("offline".into())));
    let res = next_queue(&ctx("", http, "en"), &l(), None, "RDx".into(), None).await;
    assert!(res.is_err());
}

#[test]
fn greyed_out_tracks_stay_out_and_episodes_name_their_show() {
    let row = |id: &str, grey: bool| {
        let mut r = json!({
            "playlistItemData": { "videoId": id },
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": text("Song") } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": text("Band") } },
            ],
        });
        if grey {
            r["musicItemRendererDisplayPolicy"] =
                "MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT".into();
        }
        json!({ "musicResponsiveListItemRenderer": r })
    };
    let episode = json!({ "musicMultiRowListItemRenderer": {
        "title": { "runs": [{ "text": "Episode 1", "navigationEndpoint": { "watchEndpoint": { "videoId": "eeeeeeeeeee" } } }] },
        "subtitle": text("3 days ago"),
        "secondTitle": text("The Show"),
        "onTap": { "watchEndpoint": { "videoId": "eeeeeeeeeee" } },
    }});
    let data =
        json!({ "contents": [row("aaaaaaaaaaa", false), row("bbbbbbbbbbb", true), episode] });
    let got = extract_all_tracks(&data, &l());
    assert_eq!(ids(&got), ["aaaaaaaaaaa", "eeeeeeeeeee"]);
    assert_eq!(got[1].artist, "The Show");
    let page = json!({ "contents": [{ "musicShelfRenderer": {
        "title": text("Songs"),
        "contents": data["contents"],
    }}]});
    let shelves = parse_shelves(&page, &l());
    assert_eq!(ids(&shelves[0].items), ["aaaaaaaaaaa", "eeeeeeeeeee"]);
}

#[test]
fn radio_keeps_the_song_and_skips_its_music_video_twin() {
    let panel = |id: &str, title: &str| json!({ "playlistPanelVideoRenderer": { "videoId": id, "title": text(title) } });
    let data = json!({ "contents": [
        { "playlistPanelVideoWrapperRenderer": {
            "primaryRenderer": panel("aaaaaaaaaaa", "Song"),
            "counterpart": [{ "counterpartRenderer": panel("bbbbbbbbbbb", "Song (Video)") }],
        }},
        panel("ccccccccccc", "Other"),
    ]});
    assert_eq!(
        ids(&extract_all_tracks(&data, &l())),
        ["aaaaaaaaaaa", "ccccccccccc"]
    );
}

#[tokio::test]
async fn watch_queue_reads_panel_tracks_without_a_seed_video() {
    let (http, log) = answering(
        json!({ "contents": { "playlistPanelRenderer": { "contents": [
            { "playlistPanelVideoRenderer": {
                "videoId": "ZP69PLBqFUo",
                "title": text("Song"),
                "longBylineText": { "runs": [{ "text": "Some Artist" }, { "text": " • " }, { "text": "Album" }] },
                "lengthText": text("3:21"),
            }}
        ]}}}),
    );
    let q = next_queue(
        &ctx("", http, "en"),
        &l(),
        None,
        "RDAMVMZP69PLBqFUo".into(),
        None,
    )
    .await
    .unwrap();
    let t = &q.tracks[0];
    assert_eq!(
        (
            t.id.as_str(),
            t.title.as_str(),
            t.artist.as_str(),
            t.duration_sec
        ),
        ("ZP69PLBqFUo", "Song", "Some Artist", Some(201.0))
    );
    let sent = log.lock().unwrap();
    assert!(sent[0].url.contains("/youtubei/v1/next?"));
    assert!(sent[0].body.get("videoId").is_none());
    assert!(sent[0].body.get("params").is_none());
}

#[test]
fn playlist_root_skips_the_suggestions_shelf_but_reads_mixes_from_a_plain_shelf() {
    let page = playlist_page_of(
        vec![item("aaaaaaaaaaa", "Mine")],
        vec![item("bbbbbbbbbbb", "Suggested")],
    );
    let root = playlist_root(&page, "VLPLxyz").unwrap().to_string();
    assert!(root.contains("aaaaaaaaaaa") && !root.contains("bbbbbbbbbbb"));
    let only = playlist_page_of(vec![], vec![item("bbbbbbbbbbb", "Sug")]);
    assert!(playlist_root(&only, "VLPLempty").is_none());
    let shelf =
        json!({ "musicShelfRenderer": { "contents": [item("ddddddddddd", "High Energy")] } });
    let mix = list_page(json!([shelf]));
    let root = playlist_root(&mix, "VLRDTMAK5uyEnergy").unwrap();
    assert!(root.to_string().contains("ddddddddddd"));
    assert!(is_generated_mix_id("VLRDTMAK5uyEnergy") && is_generated_mix_id("RDTMAK5uyEnergy"));
    assert!(!is_generated_mix_id("VLPLabc"));
    assert_eq!(
        to_playlist_browse_id("RDTMAK5uyEnergy"),
        "VLRDTMAK5uyEnergy"
    );
    assert_eq!(
        to_playlist_browse_id("VLRDTMAK5uyEnergy"),
        "VLRDTMAK5uyEnergy"
    );
    assert_eq!(to_playlist_browse_id("PLabc"), "VLPLabc");
}

#[tokio::test]
async fn playlist_page_tells_empty_from_failed() {
    let (http, _) = answering(playlist_page_of(vec![], vec![item("bbbbbbbbbbb", "Sug")]));
    let page = playlist_page(&ctx("", http, "en"), &l(), "VLPLempty", None)
        .await
        .unwrap();
    assert!(page.empty && page.tracks.is_empty());
    let (http, _) = server(|_, _| fake::reply(500, ""));
    assert!(playlist_page(&ctx("", http, "en"), &l(), "VLPLx", None)
        .await
        .is_err());
    let (http, _) = answering(json!({ "responseContext": {} }));
    assert!(playlist_page(&ctx("", http, "en"), &l(), "VLRDAMVMx", None)
        .await
        .is_err());
}

#[tokio::test]
async fn playlist_page_reads_episodes_for_later() {
    let episode = json!({ "musicMultiRowListItemRenderer": {
        "title": text("Episode 1"), "subtitle": text("Show"),
        "onTap": { "watchEndpoint": { "videoId": "ccccccccccc" } },
    }});
    let (http, log) = answering(list_page(
        json!([{ "musicShelfRenderer": { "contents": [episode] } }]),
    ));
    let page = playlist_page(&ctx("", http, "en"), &l(), "VLSE", None)
        .await
        .unwrap();
    assert_eq!(ids(&page.tracks), ["ccccccccccc"]);
    assert_eq!(log.lock().unwrap()[0].body["browseId"], "VLSE");
}

#[tokio::test]
async fn own_uploaded_files_keep_their_album_cover_and_delete_id() {
    let cover = "https://i9.ytimg.com/vi_locker/uuuuuuuuuuu/locker.png?sqp=abc&rs=def";
    let album = format!("{UPLOADED_ALBUM}b_po_1");
    let link = |id: &str| json!({ "browseEndpoint": { "browseId": id } });
    let col = |name: &str, to: Value| {
        json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
            { "text": name, "navigationEndpoint": to }
        ]}}})
    };
    let watch = json!({ "watchEndpoint": {
        "videoId": "uuuuuuuuuuu",
        "watchEndpointMusicSupportedConfigs": { "watchEndpointMusicConfig": {
            "musicVideoType": "MUSIC_VIDEO_TYPE_PRIVATELY_OWNED_TRACK"
        }},
    }});
    let delete = json!({ "menuNavigationItemRenderer": { "navigationEndpoint": {
        "confirmDialogEndpoint": { "content": { "confirmDialogRenderer": { "confirmButton": {
            "buttonRenderer": { "command": { "musicDeletePrivatelyOwnedEntityCommand": {
                "entityId": "t_po_1"
            }}}
        }}}}
    }}});
    let row = json!({ "musicResponsiveListItemRenderer": {
        "playlistItemData": { "videoId": "uuuuuuuuuuu" },
        "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
            { "url": cover, "width": 120, "height": 120 }
        ]}}},
        "flexColumns": [
            col("Mine", watch),
            col("Me", link("FEmusic_library_privately_owned_artist_detaila_po_1")),
            col("Demo", link(&album)),
        ],
        "fixedColumns": [{ "musicResponsiveListItemFixedColumnRenderer": { "text": text("5:46") } }],
        "menu": { "menuRenderer": { "items": [delete] } },
    }});
    let shuffle = json!({ "musicResponsiveListItemRenderer": {
        "flexColumns": [col("Shuffle all", json!({}))],
        "navigationEndpoint": { "watchPlaylistEndpoint": { "playlistId": "MLPT" } },
    }});
    let page = |rows: Value| list_page(json!([{ "musicShelfRenderer": { "contents": rows } }]));
    let shelves = parse_shelves(&page(json!([shuffle, row, item("bbbbbbbbbbb", "B")])), &l());
    let [mine, other] = &shelves[0].items[..] else {
        panic!("{shelves:?}")
    };
    assert_eq!(mine.upload.as_deref(), Some("t_po_1"));
    assert_eq!(
        (mine.artist.as_str(), mine.duration_sec),
        ("Me", Some(346.0))
    );
    assert_eq!(mine.album_id.as_deref(), Some(album.as_str()));
    assert_eq!(mine.album.as_deref(), Some("Demo"));
    assert_eq!([&mine.cover_small, &mine.cover_large], [cover, cover]);
    assert_eq!(other.upload, None);

    let mut opened = page(json!([row]));
    opened["header"] = json!({ "musicDetailHeaderRenderer": {
        "title": text("Demo"),
        "subtitle": { "runs": [
            { "text": "Album" }, { "text": " • " },
            { "text": "Me", "navigationEndpoint": link("FEmusic_library_x") },
            { "text": " • " }, { "text": "2015" },
        ]},
    }});
    let (http, _) = answering(opened);
    let page = playlist_page(&ctx(SIGNED, http, "en"), &l(), &album, None)
        .await
        .unwrap();
    assert_eq!(
        (page.title.as_str(), page.album_artist.as_str()),
        ("Demo", "Me")
    );
    assert_eq!(page.tracks[0].upload.as_deref(), Some("t_po_1"));
    assert_eq!(page.saved, None);
}

#[tokio::test]
async fn album_page_gives_the_header_artist_for_tracks_without_one() {
    let no_artist = json!({ "musicResponsiveListItemRenderer": {
        "playlistItemData": { "videoId": "aaaaaaaaaaa" },
        "flexColumns": [{ "musicResponsiveListItemFlexColumnRenderer": { "text": text("Usseewa") } }],
    }});
    let header = json!({ "musicResponsiveHeaderRenderer": { "straplineTextOne": text("Ado") } });
    let (http, _) = answering(json!({ "contents": { "twoColumnBrowseResultsRenderer": {
        "tabs": [{ "tabRenderer": { "content": { "sectionListRenderer": { "contents": [header] } } } }],
        "secondaryContents": { "sectionListRenderer": { "contents": [
            { "musicShelfRenderer": { "contents": [no_artist, item("bbbbbbbbbbb", "B")] } }
        ]}},
    }}}));
    let page = playlist_page(&ctx("", http, "en"), &l(), "MPREb_album", None)
        .await
        .unwrap();
    assert_eq!(page.album_artist, "Ado");
    let artists: Vec<&str> = page.tracks.iter().map(|t| t.artist.as_str()).collect();
    assert_eq!(artists, ["Various", "Artist"]);
}

#[tokio::test]
async fn own_playlist_gives_a_token_for_suggestions_and_they_can_be_refreshed() {
    let mut data = playlist_page_of(vec![item("aaaaaaaaaaa", "Own")], vec![]);
    data["contents"]["twoColumnBrowseResultsRenderer"]["secondaryContents"]
        ["sectionListRenderer"]["continuations"] =
        json!([{ "nextContinuationData": { "continuation": "s1" } }]);
    // cudza playlista ma w tym miejscu token podobnych list, a nie propozycji
    assert_eq!(suggestions_token(&data), None);
    data["contents"]["twoColumnBrowseResultsRenderer"]["tabs"] =
        json!([{ "musicEditablePlaylistDetailHeaderRenderer": {} }]);
    let (http, _) = answering(data);
    let page = playlist_page(&ctx("", http, "en"), &l(), "VLPLmine", None)
        .await
        .unwrap();
    assert_eq!(ids(&page.tracks), ["aaaaaaaaaaa"]);
    assert_eq!((page.next, page.suggest.as_deref()), (None, Some("s1")));

    let shelf = |id: &str, next: &str| {
        json!({
            "contents": [item(id, "Song")],
            "continuations": [{ "reloadContinuationData": { "continuation": next } }],
        })
    };
    let first = json!({ "continuationContents": { "sectionListContinuation": {
        "contents": [{ "musicShelfRenderer": shelf("bbbbbbbbbbb", "s2") }],
        "continuations": [{ "nextContinuationData": { "continuation": "related" } }],
    }}});
    let reloaded =
        json!({ "continuationContents": { "musicShelfContinuation": shelf("ccccccccccc", "s3") } });
    for (answer, id, next) in [
        (first, "bbbbbbbbbbb", "s2"),
        (reloaded, "ccccccccccc", "s3"),
    ] {
        let (http, log) = answering(answer);
        let got = suggested_page(&ctx("", http, "en"), &l(), "s1".into())
            .await
            .unwrap();
        assert_eq!(ids(&got.tracks), [id]);
        assert_eq!(got.next.as_deref(), Some(next));
        assert_eq!(log.lock().unwrap()[0].body["continuation"], "s1");
    }
    // same podobne playlisty to brak propozycji
    let only_related = json!({ "continuationContents": { "sectionListContinuation": {
        "contents": [{ "musicCarouselShelfRenderer": { "contents": [] } }],
    }}});
    assert_eq!(suggested_songs(&only_related, &l()), (vec![], None));
}

#[tokio::test]
async fn playlist_continuation_reads_appended_items_and_the_next_token() {
    let items = [
        item("mix00000001", "A"),
        item("mix00000002", "B"),
        cont_item("cN"),
    ];
    let (http, log) = answering(json!({ "onResponseReceivedActions": [
        { "appendContinuationItemsAction": { "continuationItems": items } }
    ]}));
    let page = playlist_page(&ctx("", http, "en"), &l(), "", Some("c1".into()))
        .await
        .unwrap();
    assert_eq!(ids(&page.tracks), ["mix00000001", "mix00000002"]);
    assert_eq!(page.next.as_deref(), Some("cN"));
    assert_eq!(log.lock().unwrap()[0].body["continuation"], "c1");
}

fn entry_row(video: &str, set: &str, title: &str, artist: &str, dur: &str) -> Value {
    json!({ "musicResponsiveListItemRenderer": {
        "playlistItemData": { "videoId": video, "playlistSetVideoId": set },
        "flexColumns": [
            { "musicResponsiveListItemFlexColumnRenderer": { "text": text(title) } },
            { "musicResponsiveListItemFlexColumnRenderer": { "text": text(artist) } },
        ],
        "fixedColumns": [{ "musicResponsiveListItemFixedColumnRenderer": { "text": text(dur) } }],
    }})
}

#[test]
fn playlist_entries_keep_slot_ids_and_skip_suggestions() {
    let page = json!({ "contents": [
        { "musicPlaylistShelfRenderer": { "contents": [
            entry_row("aaaaaaaaaaa", "s1", "One", "Ado", "3:05"),
            entry_row("bbbbbbbbbbb", "s2", "Two", "Ado", "1:02:03"),
        ]}},
        { "musicShelfRenderer": {
            "title": text("Suggestions"),
            "contents": [entry_row("ccccccccccc", "s3", "Nope", "X", "2:00")],
        }},
        { "musicShelfRenderer": {
            "title": text("Vorschläge"),
            "contents": [entry_row("ddddddddddd", "s4", "Nein", "X", "2:00")],
        }},
    ]});
    let got = playlist_entries(&page);
    let titles: Vec<&str> = got.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(titles, ["One", "Two"]);
    // tytuł półki w nieznanym języku: propozycje odpadają, bo nie mają slotu w playliście
    let mut row = entry_row("eeeeeeeeeee", "", "Otro", "X", "2:00");
    row["musicResponsiveListItemRenderer"]["playlistItemData"]
        .as_object_mut()
        .unwrap()
        .remove("playlistSetVideoId");
    let unknown = json!({ "continuationContents": { "sectionListContinuation": { "contents": [
        { "musicShelfRenderer": { "title": text("Ideas"), "contents": [row] } },
    ]}}});
    assert!(playlist_entries(&unknown).is_empty());
    let continued = json!({ "onResponseReceivedActions": [{ "appendContinuationItemsAction": {
        "continuationItems": [entry_row("fffffffffff", "s6", "Three", "Ado", "2:00")]
    }}]});
    assert_eq!(playlist_entries(&continued)[0].title, "Three");
    assert_eq!(got[0].set_video_id.as_deref(), Some("s1"));
    assert_eq!(got[0].artist, "Ado");
    assert_eq!(got[0].duration_sec, Some(185.0));
    assert_eq!(got[1].duration_sec, Some(3723.0));
    assert_eq!(parse_duration("4:07"), Some(247.0));
    // na wspólnej liście czas stoi między wykonawcą a albumem i nie ma stałej kolumny
    let mut shared = entry_row("ggggggggggg", "s7", "Four", "Ado", "");
    let row = &mut shared["musicResponsiveListItemRenderer"];
    row.as_object_mut().unwrap().remove("fixedColumns");
    for extra in ["3:05", "Kyougen"] {
        let col = json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": text(extra) } });
        row["flexColumns"].as_array_mut().unwrap().push(col);
    }
    let shelf = json!({ "musicPlaylistShelfRenderer": { "contents": [shared] } });
    let got = &playlist_entries(&shelf)[0];
    assert_eq!(
        (got.album.as_str(), got.duration_sec),
        ("Kyougen", Some(185.0))
    );
    assert_eq!(parse_duration("soon"), None);
}

#[test]
fn playlist_head_treats_an_edit_header_as_ownership() {
    let own = playlist_head(&json!({ "header": { "musicPlaylistEditHeaderRenderer": {
        "privacy": "PRIVATE", "title": text("Mine")
    }}}));
    assert!(own.owned);
    assert_eq!(own.privacy.as_deref(), Some("PRIVATE"));
    assert_eq!(own.title, "Mine");
    let other = playlist_head(&json!({ "header": { "musicResponsiveHeaderRenderer": {
        "title": text("Theirs"),
        "description": { "musicDescriptionShelfRenderer": { "description": text("About") } },
    }}}));
    assert!(!other.owned);
    assert_eq!(
        (other.title.as_str(), other.description.as_str()),
        ("Theirs", "About")
    );
}

#[test]
fn a_list_names_its_author_year_and_shelves() {
    let l = Labels::default();
    let page = |head: Value, below: Value| {
        list_info(
            &json!({ "header": { "musicResponsiveHeaderRenderer": head },
                "secondaryContents": { "sectionListRenderer": { "contents": below } } }),
            &l,
        )
    };
    let link = |id: &str| json!({ "browseEndpoint": { "browseId": id } });
    let card = json!({ "musicTwoRowItemRenderer": { "title": text("Live"), "subtitle": text("Album"),
        "navigationEndpoint": link("MPREb_live") } });
    let shelf = json!({ "musicCarouselShelfRenderer": { "contents": [card],
        "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": text("Other versions") } } } });
    let songs = json!({ "musicShelfRenderer": { "contents": [entry_row("aaaaaaaaaaa", "s1", "One", "Ado", "3:05")] } });
    let runs = json!([{ "text": "Album" }, { "text": " • " }, { "text": "2013" }]);
    let album = page(
        json!({ "subtitle": { "runs": runs },
            "straplineTextOne": { "runs": [{ "text": "Band", "navigationEndpoint": link("UCband") }] } }),
        json!([songs, shelf]),
    );
    assert_eq!(
        (album.by.as_str(), album.by_id.as_deref()),
        ("Band", Some("UCband"))
    );
    assert_eq!(album.year.as_deref(), Some("2013"));
    // utwory albumu nie są półką pod nim
    let shelves: Vec<_> = album
        .shelves
        .iter()
        .map(|s| (s.title.as_str(), s.items.len()))
        .collect();
    assert_eq!(shelves, [("Other versions", 1)]);
    let face = |tap: Value| {
        json!({ "subtitle": { "runs": runs }, "facepile": { "avatarStackViewModel": {
            "text": { "content": "Lofi Girl" },
            "rendererContext": { "commandContext": { "onTap": { "innertubeCommand": tap } } } } } })
    };
    let list = page(face(link("UClofi")), json!([]));
    assert_eq!(
        (list.by.as_str(), list.by_id.as_deref()),
        ("Lofi Girl", Some("UClofi"))
    );
    assert_eq!(list.year, None);
    assert_eq!(page(face(json!(null)), json!([])).by_id, None);
}

#[tokio::test]
async fn playlist_details_pages_through_continuations() {
    let first = json!({ "contents": [{ "musicPlaylistShelfRenderer": { "contents": [
        entry_row("aaaaaaaaaaa", "s1", "One", "Ado", "3:05"), cont_item("T1")
    ]}}]});
    let rest = json!({ "x": [entry_row("bbbbbbbbbbb", "s2", "Two", "Ado", "2:00")] });
    let (http, log) = server(move |_, body| {
        let page = if body["continuation"].is_null() {
            &first
        } else {
            &rest
        };
        fake::json(200, page.clone())
    });
    let c = ctx("", http, "en");
    let page = details_page(&c, Some("VLPLmine".into()), None)
        .await
        .unwrap();
    assert_eq!(page.next.as_deref(), Some("T1"));
    assert_eq!(page.entries[0].video_id, "aaaaaaaaaaa");
    let more = details_page(&c, None, Some("T1".into())).await.unwrap();
    assert_eq!(more.entries[0].video_id, "bbbbbbbbbbb");
    assert_eq!(more.next, None);
    let sent = log.lock().unwrap();
    assert_eq!(sent[0].body["browseId"], "VLPLmine");
    assert_eq!(sent[1].body["continuation"], "T1");
}

#[test]
fn like_status_comes_from_the_player_overlay() {
    let overlays = json!({ "playerOverlayRenderer": { "actions": [
        { "likeButtonRenderer": { "likeStatus": "LIKE", "likesAllowed": true } }
    ]}});
    assert_eq!(like_status(&overlays), Some("LIKE"));
    let dislike = json!({ "actions": [{ "likeButtonRenderer": { "likeStatus": "DISLIKE" } }] });
    assert_eq!(like_status(&dislike), Some("DISLIKE"));
    assert_eq!(like_status(&Value::Null), None);
    assert_eq!(like_status(&json!({ "playerOverlayRenderer": {} })), None);
}

#[tokio::test]
async fn like_status_needs_a_session_and_reads_only_player_overlays() {
    let thumb = json!({ "likeButtonRenderer": { "likeStatus": "LIKE" } });
    let answer = json!({
        "contents": { "likeStatus": "DISLIKE" },
        "playerOverlays": { "playerOverlayRenderer": { "actions": [thumb] } },
    });
    let (http, log) = answering(answer.clone());
    let guest = like_of(&ctx("", http, "en"), "abcdefghijk").await.unwrap();
    assert_eq!(guest, None);
    assert!(log.lock().unwrap().is_empty());
    let (http, log) = answering(answer);
    let signed = like_of(&ctx(SIGNED, http, "en"), "abcdefghijk")
        .await
        .unwrap();
    assert_eq!(signed, Some("LIKE"));
    assert_eq!(log.lock().unwrap()[0].body["videoId"], "abcdefghijk");
    let out =
        json!({ "responseContext": logged_in("0"), "playerOverlays": { "likeStatus": "LIKE" } });
    let (http, _) = answering(out);
    let expired = like_of(&ctx(SIGNED, http, "en"), "abcdefghijk")
        .await
        .unwrap();
    assert_eq!(expired, None);
}

#[tokio::test]
async fn signed_in_requests_carry_the_account_headers_and_guests_none() {
    let (http, log) = answering(json!({}));
    let c = ctx(SIGNED, http, "pl");
    let body = request(&c, json!({ "browseId": "FEmusic_home" }));
    post(&c, "browse", &body, 5).await.unwrap();
    let (http, guest_log) = answering(json!({}));
    let g = ctx("", http, "en");
    post(&g, "browse", &request(&g, json!({})), 5)
        .await
        .unwrap();
    let sent = log.lock().unwrap();
    let auth = sent[0].header("authorization").unwrap();
    assert!(auth.starts_with("SAPISIDHASH "));
    assert!(auth.contains("SAPISID1PHASH") && auth.contains("SAPISID3PHASH"));
    assert_eq!(sent[0].header("x-goog-authuser"), Some("0"));
    assert_eq!(
        sent[0].header("x-origin"),
        Some("https://music.youtube.com")
    );
    assert_eq!(sent[0].header("cookie"), Some(SIGNED));
    let accept = Lang::of("pl").accept_language();
    assert_eq!(sent[0].header("accept-language"), Some(accept.as_str()));
    let client = &sent[0].body["context"]["client"];
    assert_eq!(client["clientName"], "WEB_REMIX");
    assert_eq!(client["clientVersion"], "1.20261204.01.00");
    assert_eq!(
        (client["hl"].as_str(), client["gl"].as_str()),
        (Some("pl"), Some("PL"))
    );
    assert_eq!(sent[0].body["browseId"], "FEmusic_home");
    let guest = guest_log.lock().unwrap();
    assert!(guest[0].header("authorization").is_none());
    assert!(guest[0].header("cookie").is_none());
}

#[tokio::test]
async fn charts_ask_for_the_country_and_other_pages_do_not() {
    let (http, log) = answering(json!({}));
    let c = ctx("", http, "de");
    for id in ["FEmusic_charts", "FEmusic_explore"] {
        browse_page(&c, &Labels::default(), Some(id.into()), None, None, None)
            .await
            .unwrap();
    }
    let sent = log.lock().unwrap();
    assert_eq!(sent[0].body["formData"]["selectedValues"], json!(["DE"]));
    assert!(sent[1].body.get("formData").is_none());
}

async fn session_with(status: u16, body: Value) -> &'static str {
    let (http, _) = server(move |_, _| fake::reply(status, &body.to_string()));
    session_state(&ctx(SIGNED, http, "en")).await
}

#[tokio::test]
async fn session_check_tells_signed_out_from_network_trouble() {
    let menu = json!([{ "multiPageMenuRenderer": {} }]);
    let out = json!({ "responseContext": logged_in("0"), "actions": menu });
    assert_eq!(session_with(200, out).await, "out");
    assert_eq!(session_with(401, json!({})).await, "out");
    assert_eq!(session_with(403, json!("denied")).await, "inconclusive");
    assert_eq!(session_with(500, json!({})).await, "network");
    let account = json!([{ "multiPageMenuRenderer": { "accountItem": {} } }]);
    let signed = json!({ "responseContext": logged_in("1"), "actions": account });
    assert_eq!(session_with(200, signed).await, "in");
    let flag_only = json!({ "responseContext": logged_in("1") });
    assert_eq!(session_with(200, flag_only.clone()).await, "in");
    assert_eq!(session_with(200, json!({ "actions": menu })).await, "out");
    let (http, _) = server(|_, _| (0, Err("offline".into())));
    assert_eq!(session_state(&ctx(SIGNED, http, "en")).await, "network");
    let (http, log) = answering(flag_only);
    assert_eq!(session_state(&ctx("NID=1", http, "en")).await, "out");
    assert!(log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn account_name_comes_from_the_active_account_header() {
    let header = json!({ "activeAccountHeaderRenderer": {
        "accountName": text("Ada Lovelace"),
        "email": { "simpleText": "ada@example.com" },
        "accountPhoto": { "thumbnails": [{ "url": "https://i.ytimg.com/a.jpg" }] },
    }});
    let popup = json!({ "popup": { "multiPageMenuRenderer": { "header": header } } });
    let (http, log) = answering(json!({
        "responseContext": logged_in("1"),
        "actions": [{ "openPopupAction": popup }],
    }));
    let p = account(&ctx(SIGNED, http, "en")).await.unwrap();
    assert_eq!(p.name, "Ada Lovelace");
    assert_eq!(p.email.as_deref(), Some("ada@example.com"));
    assert_eq!(p.avatar_url.as_deref(), Some("https://i.ytimg.com/a.jpg"));
    assert!(log.lock().unwrap()[0].url.contains("account/account_menu"));
    let (http, _) = answering(json!({}));
    assert!(account(&ctx("", http, "en")).await.is_none());
}

#[tokio::test]
async fn actions_send_the_session_and_return_a_created_playlist_id() {
    let (http, log) = answering(json!({
        "responseContext": logged_in("1"),
        "status": "STATUS_SUCCEEDED",
        "actions": [{ "createPlaylistAction": { "playlistId": "VLPLcreatedxyz" } }],
    }));
    let c = ctx(SIGNED, http, "en");
    let fields = json!({ "title": "ZenithQA401", "privacyStatus": "PRIVATE" });
    let id = action(&c, "playlist/create", fields).await.unwrap();
    assert_eq!(id.as_deref(), Some("PLcreatedxyz"));
    let sent = log.lock().unwrap();
    assert!(sent[0].url.contains("/youtubei/v1/playlist/create?"));
    let auth = sent[0].header("authorization").unwrap();
    assert!(auth.starts_with("SAPISIDHASH "));
    assert_eq!(sent[0].body["title"], "ZenithQA401");
}

async fn act(
    cookie: &'static str,
    status: u16,
    body: Value,
    endpoint: &str,
) -> (Result<Option<String>, String>, usize) {
    let (http, log) = server(move |_, _| fake::reply(status, &body.to_string()));
    let res = action(
        &ctx(cookie, http, "en"),
        endpoint,
        json!({ "playlistId": "PLx" }),
    )
    .await;
    let sent = log.lock().unwrap().len();
    (res, sent)
}

#[tokio::test]
async fn actions_map_a_lost_session_and_api_errors() {
    let expired = Err(SESSION_EXPIRED.to_string());
    let out = json!({ "responseContext": logged_in("0"), "status": "STATUS_SUCCEEDED" });
    assert_eq!(
        act(SIGNED, 200, out, "playlist/delete").await,
        (expired.clone(), 1)
    );
    assert_eq!(
        act(SIGNED, 401, json!({}), "playlist/delete").await,
        (expired.clone(), 1)
    );
    assert_eq!(
        act("", 200, json!({}), "playlist/delete").await,
        (expired, 0)
    );
    assert_eq!(
        act(SIGNED, 500, json!({}), "like/like").await.0,
        Err("like/like HTTP 500".into())
    );
    let api = json!({ "error": { "message": "nope" } });
    assert_eq!(
        act(SIGNED, 200, api, "like/like").await.0,
        Err("like/like: nope".into())
    );
    let link = "https://music.youtube.com/playlist?list=PLx&jct=tok";
    let invite = json!({ "status": "STATUS_SUCCEEDED", "collaborationInviteLink": link });
    assert_eq!(
        act(SIGNED, 200, invite, "browse/edit_playlist").await.0,
        Ok(Some(link.into()))
    );
    let failed = json!({ "status": "STATUS_FAILED" });
    assert_eq!(
        act(SIGNED, 200, failed, "browse/edit_playlist").await.0,
        Err("browse/edit_playlist: STATUS_FAILED".into())
    );
    assert_eq!(
        act(SIGNED, 200, json!({}), "like/removelike").await.0,
        Ok(None)
    );
    // ciasteczko konta podpisuje tylko zmiany, o które prosi okno
    assert_eq!(
        act(SIGNED, 200, json!({}), "account/set_setting").await,
        (Err("account/set_setting: not allowed".into()), 0)
    );
    let (http, _) = server(|_, _| fake::reply(200, "<html>"));
    let res = action(&ctx(SIGNED, http, "en"), "like/like", json!({})).await;
    assert_eq!(res, Err("like/like: bad response".into()));
    let (http, log) = server(|_, _| fake::reply(200, "{}"));
    let spoofed = json!({ "context": { "client": { "clientName": "X" } } });
    let res = action(&ctx(SIGNED, http, "en"), "like/like", spoofed).await;
    assert_eq!(res, Err("like/like: not allowed".into()));
    assert!(log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn browse_continuation_sends_the_token_and_visitor_in_the_body() {
    let fx = load(HOME);
    let (http, log) = answering(fx["pl"][1].clone());
    let c = ctx("", http, "pl");
    let token = continuation_token(&fx["pl"][0]).unwrap();
    let got = browse_page(
        &c,
        &l(),
        None,
        None,
        Some(token.clone()),
        Some("VIS".into()),
    )
    .await
    .unwrap();
    assert!(got.sections.iter().any(|s| s.title == "Nowości"));
    assert!(got.next.is_some());
    let sent = log.lock().unwrap();
    assert_eq!(sent[0].body["continuation"], json!(token));
    assert!(sent[0].body.get("browseId").is_none());
    assert_eq!(sent[0].body["context"]["client"]["visitorData"], "VIS");
    assert!(!sent[0].url.contains("ctoken"));
}

#[tokio::test]
async fn browse_page_gives_shelves_chips_visitor_and_artist_header() {
    let (http, log) = answering(load(HOME)["pl"][0].clone());
    let home = Some("FEmusic_home".to_string());
    let got = browse_page(
        &ctx("", http, "pl"),
        &l(),
        home,
        Some("  ".into()),
        None,
        None,
    )
    .await
    .unwrap();
    assert!(!got.sections.is_empty() && !got.chips.is_empty());
    assert!(got.visitor.is_some() && got.next.is_some() && got.header.is_none());
    let body = log.lock().unwrap()[0].body.clone();
    assert_eq!(body["browseId"], "FEmusic_home");
    assert!(body.get("params").is_none());
    let (http, _) = answering(load(ARTIST));
    let channel = Some("UC_kRDKYrUlrbtrSiyu5Tflg".to_string());
    let artist = browse_page(&ctx("", http, "en"), &l(), channel, None, None, None)
        .await
        .unwrap();
    assert_eq!(artist.header.unwrap().name, "Daft Punk");
}

#[tokio::test(start_paused = true)]
async fn browse_retries_a_dropped_request_once_and_reports_errors() {
    let tries = Arc::new(Mutex::new(0));
    let n = tries.clone();
    let (http, _) = server(move |_, _| {
        let mut n = n.lock().unwrap();
        *n += 1;
        if *n == 1 {
            (0, Err("connection reset".into()))
        } else {
            fake::json(200, json!({ "contents": {} }))
        }
    });
    let c = ctx("", http, "en");
    let explore = json!({ "browseId": "FEmusic_explore" });
    assert!(browse(&c, explore, None).await.is_ok());
    assert_eq!(*tries.lock().unwrap(), 2);
    let (http, _) = server(|_, _| fake::reply(403, "denied"));
    let err = browse(&ctx("", http, "en"), json!({}), None)
        .await
        .unwrap_err();
    assert_eq!(err, "HTTP 403: denied");
    let (http, _) = answering(json!({ "error": { "code": 400 } }));
    let err = browse(&ctx("", http, "en"), json!({}), None)
        .await
        .unwrap_err();
    assert_eq!(err, r#"ytm error: {"code":400}"#);
}

#[tokio::test]
async fn library_pages_map_artists_to_channels_and_follow_continuations() {
    let lib_row = |id: &str, title: &str| {
        json!({ "musicResponsiveListItemRenderer": {
            "navigationEndpoint": { "browseEndpoint": { "browseId": id } },
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": text(title) } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": text("12 songs") } },
            ],
        }})
    };
    let shuffle = json!({ "musicResponsiveListItemRenderer": {
        "flexColumns": [{ "musicResponsiveListItemFlexColumnRenderer": { "text": text("Shuffle all") } }],
        "navigationEndpoint": { "watchPlaylistEndpoint": { "playlistId": "MLCT", "params": "x" } },
    }});
    let first = list_page(json!([{ "musicShelfRenderer": {
        "contents": [shuffle, lib_row("MPLAUCone", "First")],
        "continuations": [{ "nextContinuationData": { "continuation": "tok1" } }],
    }}]));
    let second = json!({ "continuationContents": { "musicShelfContinuation": {
        "contents": [lib_row("MPLAUCtwo", "Second")],
    }}});
    let (http, _) = server(move |_, body| {
        let page = if body["continuation"].is_null() {
            &first
        } else {
            &second
        };
        fake::json(200, page.clone())
    });
    let c = ctx(SIGNED, http, "en");
    let id = Some("FEmusic_library_corpus_track_artists".to_string());
    let page = browse_page(&c, &l(), id, None, None, None).await.unwrap();
    let items = &page.sections[0].items;
    assert_eq!(ids(items), ["UCone"]);
    assert_eq!(items[0].kind, "artist");
    assert_eq!(page.next.as_deref(), Some("tok1"));
    let more = browse_page(&c, &l(), None, None, Some("tok1".into()), None)
        .await
        .unwrap();
    assert_eq!(ids(&more.sections[0].items), ["UCtwo"]);
    assert_eq!(more.next, None);
}

#[test]
fn library_playlists_come_from_the_grid_shape() {
    let two_row = |id: &str, title: &str| {
        let nav = json!({ "browseEndpoint": { "browseId": format!("VL{id}") } });
        json!({ "musicTwoRowItemRenderer": {
            "title": { "runs": [{ "text": title, "navigationEndpoint": nav }] },
            "subtitle": text("Playlist"),
            "navigationEndpoint": nav,
            "thumbnailRenderer": { "musicThumbnailRenderer": {
                "thumbnail": { "thumbnails": [{ "url": "https://i.ytimg.com/x.jpg" }] }
            }},
        }})
    };
    let grid = json!({ "gridRenderer": { "items": [two_row("PLaaa", "Gym"), two_row("PLbbb", "Sleepy")] } });
    let s = parse_shelves(&list_page(json!([grid])), &l());
    let got: Vec<(&str, &str, &str)> = s[0]
        .items
        .iter()
        .map(|t| (t.id.as_str(), t.kind, t.title.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("VLPLaaa", "playlist", "Gym"),
            ("VLPLbbb", "playlist", "Sleepy")
        ]
    );
    assert_eq!(s[0].layout, Some("grid"));
}

#[tokio::test]
async fn home_shelves_follow_the_requested_language() {
    let hit = json!({ "musicTwoRowItemRenderer": {
        "title": text("A Hit"), "subtitle": text("Artist"),
        "navigationEndpoint": { "watchEndpoint": { "videoId": "abcdefghijk" } },
        "lengthText": text("3:21"),
    }});
    let (http, log) = answering(list_page(json!([carousel("Latest releases", vec![hit])])));
    let home = Some("FEmusic_home".to_string());
    let page = browse_page(&ctx("", http, "pl"), &l(), home, None, None, None)
        .await
        .unwrap();
    assert_eq!(page.sections[0].items[0].duration_sec, Some(201.0));
    let sent = log.lock().unwrap();
    assert_eq!(sent[0].body["context"]["client"]["hl"], "pl");
}

#[tokio::test]
#[ignore = "talks to youtube"]
async fn live_related_songs_stand_in_for_an_empty_radio() {
    let got = songs_like("OPf0YbXqDm0", &json!({ "lang": "pl" })).await;
    let got = got.unwrap();
    println!("{} songs, first {}", got.len(), got[0]);
    assert!(got.len() > 5 && got.iter().all(|t| t["id"] != "OPf0YbXqDm0"));
}

#[tokio::test]
async fn related_tab_gives_shelves_and_the_about_text() {
    let tab =
        json!({ "tabRenderer": { "endpoint": { "browseEndpoint": { "browseId": "MPTRt_abc" } } } });
    let similar = carousel(
        "Similar",
        vec![card(
            "X",
            "",
            json!({ "watchEndpoint": { "videoId": "abcdefghijk" } }),
        )],
    );
    let about =
        json!({ "musicDescriptionShelfRenderer": { "description": text("About the song") } });
    let (http, log) = server(move |url, _| {
        if url.contains("/next?") {
            fake::json(200, json!({ "tabs": [tab] }))
        } else {
            fake::json(200, json!({ "contents": [about, similar] }))
        }
    });
    let got = related(&ctx("", http, "en"), &l(), "abcdefghijk")
        .await
        .unwrap();
    assert_eq!(got.about.as_deref(), Some("About the song"));
    assert_eq!(got.sections[0].title, "Similar");
    assert_eq!(log.lock().unwrap()[1].body["browseId"], "MPTRt_abc");
    let (http, log) = answering(json!({}));
    let none = related(&ctx("", http, "en"), &l(), "abcdefghijk")
        .await
        .unwrap();
    assert!(none.sections.is_empty() && none.about.is_none());
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[test]
fn track_json_matches_the_frontend_shape() {
    let nav = json!({ "watchEndpoint": { "videoId": "abcdefghijk" } });
    let shelf = carousel(
        "S",
        vec![card(
            "Song",
            "https://lh3.googleusercontent.com/x=s100",
            nav,
        )],
    );
    let v = serde_json::to_value(&parse_shelves(&shelf, &l())[0]).unwrap();
    let keys: Vec<&str> = v["items"][0]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "id",
            "type",
            "title",
            "artist",
            "cover",
            "coverSmall",
            "coverLarge"
        ]
    );
    assert_eq!(
        v["items"][0]["coverSmall"],
        "https://lh3.googleusercontent.com/x=s120"
    );
    assert!(v.get("more").is_none() && v.get("layout").is_none());
}

#[test]
fn channel_paths_resolve_to_a_browse_id() {
    assert!(resolvable_path("/@daftpunk"));
    assert!(resolvable_path("/c/Daft%20Punk"));
    for bad in [
        "@daftpunk",
        "/@a b",
        "/@x?y=1",
        "//evil.com",
        &format!("/{}", "a".repeat(200)),
    ] {
        assert!(!resolvable_path(bad), "{bad}");
    }
    let data = json!({"endpoint": {"browseEndpoint": {"browseId": "UC_kRDKYrUlrbtrSiyu5Tflg"}}});
    assert_eq!(
        resolved_browse_id(&data).as_deref(),
        Some("UC_kRDKYrUlrbtrSiyu5Tflg")
    );
    assert_eq!(
        resolved_browse_id(&json!({"endpoint": {"urlEndpoint": {}}})),
        None
    );
}

#[tokio::test]
#[ignore = "talks to youtube"]
async fn daily_search_and_home() {
    let cfg = crate::ytm_api::current_innertube();
    let ctx = Ctx {
        http: Http::api().unwrap(),
        lang: Lang::of("en"),
        cookie: String::new(),
        client_version: cfg.client_version,
        api_key: cfg.api_key,
        who: Identity::default(),
    };
    let l = l();
    let query = Some("daft punk one more time".into());
    let found = search(&ctx, &l, query, None, None).await.expect("search");
    let songs: usize = found.sections.iter().map(|s| s.items.len()).sum();
    println!("search: {songs} rows, {} chips", found.chips.len());
    assert!(songs >= 10 && found.chips.len() >= 3);

    let id = Some("FEmusic_home".into());
    let home = browse_page(&ctx, &l, id, None, None, None)
        .await
        .expect("home");
    let full = home.sections.iter().filter(|s| s.items.len() >= 4).count();
    println!("home: {full} shelves, next page {}", home.next.is_some());
    assert!(full >= 2 && home.next.is_some());
}

fn marked(mut v: Value, renderer: &str, key: &str) -> Value {
    let badge = json!({ "icon": { "iconType": "MUSIC_EXPLICIT_BADGE" } });
    v[renderer][key] = json!([{ "musicInlineBadgeRenderer": badge }]);
    v
}

#[test]
fn explicit_badge_is_read_from_rows_and_cards() {
    let s = parse_shelves(&load(HOME), &l());
    let marked_ids: Vec<&str> = s
        .iter()
        .flat_map(|x| &x.items)
        .filter(|t| t.explicit)
        .map(|t| t.id.as_str())
        .collect();
    assert!(marked_ids.iter().all(|id| id.starts_with("MPREb_")));
    assert!(!marked_ids.is_empty());

    let rude = marked(
        item("rudesong001", "Rude"),
        "musicResponsiveListItemRenderer",
        "badges",
    );
    let page = carousel("Songs", vec![rude, item("cleansong01", "Clean")]);
    let found = all_items(&page);
    assert_eq!(
        found.iter().map(|t| t.explicit).collect::<Vec<_>>(),
        [true, false]
    );
    let sent = serde_json::to_value(&found).unwrap();
    assert_eq!(sent[0]["explicit"], true);
    assert!(sent[1].get("explicit").is_none());
}

#[tokio::test]
async fn unmarked_songs_are_looked_up_once_and_clean_versions_stay() {
    let (http, log) = server(|_, body| {
        let q = body["query"].as_str().unwrap_or("");
        if q.starts_with("Offline") {
            return fake::json(500, json!({}));
        }
        let title = q
            .trim_end_matches(" Band")
            .trim_start_matches("Band - ")
            .trim_end_matches(" ft. Guest");
        let other = row("wrongartist", title, &["Somebody Else", " • ", "Album"]);
        let hit = row("songversion", title, &["Band", " • ", "Album"]);
        let badge = |r| marked(r, "musicResponsiveListItemRenderer", "badges");
        let rows = if q.starts_with("Soft") {
            vec![badge(other), hit]
        } else {
            vec![other, badge(hit)]
        };
        fake::json(200, carousel("Songs", rows))
    });
    let c = ctx("", http, "en");
    let ask = || {
        [
            ("xpl_video01", "Band - Rude (Official Video)"),
            ("xpl_video02", "Soft"),
            ("xpl_video03", "Rude (Clean Version)"),
            ("xpl_video04", "Offline"),
            ("xpl_video05", "Still Rude ft. Guest"),
        ]
        .map(|(id, title)| Song {
            id: id.into(),
            title: title.into(),
            artist: "Band • Album".into(),
        })
        .into()
    };
    assert_eq!(
        explicit_among(&c, ask()).await.0,
        ["xpl_video01", "xpl_video05"]
    );
    assert_eq!(log.lock().unwrap().len(), 4);
    assert_eq!(
        explicit_among(&c, ask()).await.0,
        ["xpl_video01", "xpl_video05"]
    );
    assert_eq!(
        log.lock().unwrap().len(),
        5,
        "only the failed one is asked again"
    );
}

#[test]
fn restricted_mode_adds_the_safety_flag_next_to_the_client() {
    let client = json!({ "clientName": "WEB_REMIX" });
    assert_eq!(
        context_for(client.clone(), false),
        json!({ "client": client })
    );
    let safe = context_for(client.clone(), true);
    assert_eq!(safe["client"], client);
    assert_eq!(safe["user"]["enableSafetyMode"], true);
}

#[test]
fn release_shelves_keep_albums_with_their_year_and_kind() {
    let card = |id: &str, title: &str, sub: &[&str]| {
        let runs: Vec<Value> = sub.iter().map(|t| json!({ "text": t })).collect();
        json!({ "musicTwoRowItemRenderer": {
            "title": { "runs": [{ "text": title }] },
            "subtitle": { "runs": runs },
            "navigationEndpoint": { "browseEndpoint": { "browseId": id, "browseEndpointContextSupportedConfigs": {
                "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ALBUM" }
            } } }
        } })
    };
    let shelf = |cards: Vec<Value>| json!({ "musicCarouselShelfRenderer": { "contents": cards } });
    let page = json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [{ "tabRenderer": {
        "content": { "sectionListRenderer": { "contents": [
            {},
            shelf(vec![card("MPREb_1", "Long Play", &["2026"])]),
            shelf(vec![
                card("MPREb_2", "One Song", &["Singiel", " • ", "2025"]),
                card("MPREb_3", "No Year", &["Singiel"]),
            ]),
            shelf(vec![card("VLPL1", "A Playlist", &["Playlista", " • ", "2025"])]),
        ] } }
    } }] } } });
    let got: Vec<Vec<(String, String, i32)>> = parse::release_shelves(&page, &Labels::default())
        .into_iter()
        .map(|rows| {
            rows.into_iter()
                .map(|r| (r.track.title, r.kind, r.year))
                .collect()
        })
        .collect();
    assert_eq!(
        got,
        [
            vec![("Long Play".to_string(), String::new(), 2026)],
            vec![("One Song".to_string(), "Singiel".to_string(), 2025)],
        ]
    );
}

#[test]
fn only_an_album_an_artist_or_a_list_has_a_page_to_ask_for_early() {
    for id in [
        "MPREb_a1",
        "UCabc",
        "VLPL1",
        "PL12345678901",
        "RDCLAK5uy",
        "MPSPPL1",
    ] {
        assert!(is_page_id(id), "{id}");
    }
    // drugi to id filmu, które tylko zaczyna się jak playlista
    for id in [
        "dQw4w9WgXcQ",
        "PLw4w9WgXcQ",
        "mix:radio:11:UCabc",
        "spotify:album:1",
        "lib:5",
        "",
    ] {
        assert!(!is_page_id(id), "{id}");
    }
}

#[test]
fn greyed_songs_of_an_announced_album_are_not_out_yet() {
    let row = |id: &str, out: bool| {
        let mut r = json!({ "playlistItemData": { "videoId": id } });
        if !out {
            r["musicItemRendererDisplayPolicy"] =
                json!("MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT");
        }
        json!({ "musicResponsiveListItemRenderer": r })
    };
    let album = json!({ "contents": { "twoColumnBrowseResultsRenderer": { "secondaryContents": {
        "sectionListRenderer": { "contents": [{ "musicShelfRenderer": { "contents": [
            row("a", true), row("b", false), row("c", true), row("d", false)
        ] } }] }
    } } } });
    assert_eq!(parse::tracks_out(&album), (vec!["a", "c"], 4));
    assert_eq!(parse::tracks_out(&json!({})), (vec![], 0));
}

#[test]
fn the_charts_page_lists_countries_and_the_one_it_shows() {
    let pick = |code: &str, on: bool| json!({ "payload": { "musicFormBooleanChoice": { "opaqueToken": code, "selected": on } } });
    let page = json!({ "frameworkUpdates": { "entityBatchUpdate": { "mutations": [
        { "payload": { "musicForm": {} } }, pick("ZZ", false), pick("PL", true)
    ] } } });
    let (all, chosen) = parse::chart_countries(&page);
    assert_eq!(all, ["ZZ", "PL"]);
    assert_eq!(chosen.as_deref(), Some("PL"));
    assert_eq!(parse::chart_countries(&json!({})), (vec![], None));
}

#[test]
fn a_heart_without_an_answer_waits_for_the_same_account() {
    let late = [
        "error sending request",
        "like/like timed out",
        "like/like HTTP 503",
        "like/like HTTP 429",
    ];
    assert!(late.iter().all(|e| no_answer("like/like", e)));
    let refused = ["like/like HTTP 400", "like/like: nope", SESSION_EXPIRED];
    assert!(!refused.iter().any(|e| no_answer("like/like", e)));

    let mut u = Unsent::default();
    u.keep("a", "x", "LIKE");
    u.keep("a", "x", "INDIFFERENT");
    u.keep("a", "y", "LIKE");
    let back: Unsent = serde_json::from_str(&serde_json::to_string(&u).unwrap()).unwrap();
    let want = [("x", "INDIFFERENT"), ("y", "LIKE")].map(|(i, s)| (i.into(), s.into()));
    assert_eq!(back.of("a"), want);
    assert!(back.of("b").is_empty() && back.of("").is_empty());
    u.keep("b", "z", "LIKE");
    assert_eq!(u.of("b").len(), 1);
    assert!(u.of("a").is_empty());
}
