//! Obróbka stron sprawdzana na odpowiedziach w kształcie YouTube Music.

use super::*;

const PLAYLIST: &str = "MUSIC_PAGE_TYPE_PLAYLIST";
const LH3: &str = "https://lh3.googleusercontent.com/c=w226-h226-l90-rj";

fn list(id: &str, title: &str) -> Value {
    card(title, LH3, browse_ep(id, PLAYLIST))
}

fn song(id: &str, title: &str) -> Value {
    card(title, LH3, json!({ "watchEndpoint": { "videoId": id } }))
}

fn shelf(title: &str, ids: &[&str]) -> Section {
    let track = |id: &&str| Track {
        id: (*id).into(),
        kind: "track",
        ..Default::default()
    };
    Section {
        title: title.into(),
        items: ids.iter().map(track).collect(),
        ..Default::default()
    }
}

fn titles(sections: &[Section]) -> Vec<&str> {
    sections.iter().map(|s| s.title.as_str()).collect()
}

fn item_ids(v: &Value) -> Vec<&str> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap())
        .collect()
}

/// Udawany YouTube Music ze stronami pod `browseId[::params]`, tokenem kontynuacji albo „next”.
fn by_page(pages: Vec<(&'static str, Value)>) -> (Http, Log) {
    server(move |url, body| {
        let id = body["continuation"].as_str().or(body["browseId"].as_str());
        let key = match (url.contains("/next?"), id, body["params"].as_str()) {
            (true, ..) => "next".to_string(),
            (_, Some(id), Some(p)) => format!("{id}::{p}"),
            (_, id, _) => id.unwrap_or_default().to_string(),
        };
        match pages.iter().find(|(k, _)| *k == key) {
            Some((_, page)) => fake::json(200, page.clone()),
            None => fake::reply(404, ""),
        }
    })
}

#[test]
fn shelves_with_a_repeated_or_empty_title_go_and_repeated_items_stay_once() {
    let out = dedupe_sections(vec![
        shelf("Hits", &["a", "b", "a"]),
        shelf(" hits ", &["c"]),
        shelf(" ", &["d"]),
        shelf("New", &["e"]),
    ]);
    assert_eq!(titles(&out), ["Hits", "New"]);
    assert_eq!(ids(&out[0].items), ["a", "b"]);
}

#[tokio::test]
async fn explore_puts_the_chosen_country_on_trending_and_orders_shelves_like_the_app() {
    let album = card("Album", LH3, browse_ep("MPREb_a", "MUSIC_PAGE_TYPE_ALBUM"));
    let page = list_page(json!([
        carousel("Moods & genres", vec![list("VLPLmood", "Chill")]),
        carousel("Music videos", vec![song("vvvvvvvvvvv", "Clip")]),
        carousel("Trending", vec![song("ttttttttttt", "Local hit")]),
        carousel("New albums & singles", vec![album]),
    ]));
    let charts = list_page(json!([carousel(
        "Video charts",
        vec![
            list("VLPLtop", "Top 100"),
            list("VLPLtrend", "Trending 20 Poland")
        ],
    )]));
    let top = playlist_page_of(
        vec![item("aaaaaaaaaaa", "One"), item("bbbbbbbbbbb", "Two")],
        vec![],
    );
    let (http, _) = by_page(vec![
        ("FEmusic_explore", page),
        ("FEmusic_charts", charts),
        ("VLPLtrend", top),
    ]);
    let c = ctx("", http, "en");
    let out = explore(&c, &l(), true).await;
    let order = [
        "New albums & singles",
        "Trending",
        "Music videos",
        "Moods & genres",
    ];
    assert_eq!(titles(&out), order);
    assert_eq!(ids(&out[1].items), ["aaaaaaaaaaa", "bbbbbbbbbbb"]);
    // bez kraju z ustawień zostaje „Na czasie” z łącza
    let out = explore(&c, &l(), false).await;
    assert_eq!(ids(&out[1].items), ["ttttttttttt"]);

    let fresh = list_page(json!([carousel(
        "New albums",
        vec![list("VLPLnew", "New")]
    )]));
    let (http, _) = by_page(vec![
        ("FEmusic_explore", json!({ "contents": {} })),
        ("FEmusic_new_releases", fresh),
    ]);
    assert_eq!(
        titles(&explore(&ctx("", http, "en"), &l(), false).await),
        ["New albums"]
    );
}

#[tokio::test]
async fn a_home_page_without_shelves_gives_way_to_explore_and_then_to_an_error() {
    let empty = || {
        let text = json!({ "runs": [{ "text": "Not available" }] });
        list_page(json!([{ "messageRenderer": { "text": text } }]))
    };
    let mut parts = Vec::new();
    shape(&empty(), &mut parts);
    assert!(parts.contains(&"messageRenderer".into()) && parts.contains(&"Not available".into()));
    let new = list_page(json!([carousel(
        "New videos",
        vec![song("vvvvvvvvvvv", "Clip")]
    )]));
    let (http, _) = by_page(vec![("FEmusic_home", empty()), ("FEmusic_explore", new)]);
    let page = home(&ctx("", http, "en"), &Labels::of("en")).await;
    assert_eq!(titles(&page.unwrap().sections), ["New videos"]);
    let (http, _) = by_page(vec![("FEmusic_home", empty())]);
    let page = home(&ctx("", http, "en"), &Labels::of("en")).await;
    assert_eq!(page.unwrap_err(), EMPTY_PAGE);
}

#[tokio::test]
async fn charts_open_the_trending_20_list_above_the_shelves_for_the_picked_country() {
    let page = list_page(json!([carousel(
        "Top playlists",
        vec![
            list("VLPLtop", "Top 100 Songs"),
            list("VLPLtrend", "Trending 20 Poland")
        ],
    )]));
    let top = playlist_page_of(vec![item("aaaaaaaaaaa", "One")], vec![]);
    let (http, log) = by_page(vec![("FEmusic_charts", page), ("VLPLtrend", top)]);
    let page = json!(charts(&ctx("", http, "en"), &l(), "PL").await.unwrap());
    let sections = page["sections"].as_array().unwrap();
    assert_eq!(sections[0]["title"], "Trending 20 Poland");
    assert_eq!(item_ids(&sections[0]["items"]), ["aaaaaaaaaaa"]);
    assert_eq!(sections[1]["title"], "Top playlists");
    let sent = log.lock().unwrap();
    assert_eq!(sent[0].body["formData"]["selectedValues"], json!(["PL"]));
}

#[tokio::test]
async fn a_mood_page_gets_the_home_chip_mixes_on_top_only_with_an_account() {
    let chip = json!({ "chipCloudChipRenderer": {
        "text": text("Chill"),
        "navigationEndpoint": { "browseEndpoint": { "browseId": "FEmusic_home", "params": "CHILL" } },
    }});
    let home = json!({ "contents": { "sectionListRenderer": {
        "header": { "chipCloudRenderer": { "chips": [chip] } },
        "contents": [],
    }}});
    let mixes = vec![
        list("VLRDTMAK5uy_chill", "Chill Mix"),
        list("VLPLother", "Other"),
    ];
    let feed = list_page(json!([carousel("Mixed for you: chill", mixes)]));
    let mood = list_page(json!([carousel(
        "Chill classics",
        vec![list("VLPLchill", "Classics")]
    )]));
    let id = "FEmusic_moods_and_genres_category::P";
    let pages = vec![
        ("FEmusic_moods_and_genres_category::P", mood),
        ("FEmusic_home", home),
        ("FEmusic_home::CHILL", feed),
    ];
    let (http, _) = by_page(pages.clone());
    let out = mood_page(&ctx(SIGNED, http, "en"), &l(), id, "chill ").await;
    assert_eq!(titles(&out), ["Mixes for you", "Chill classics"]);
    assert_eq!(ids(&out[0].items), ["VLRDTMAK5uy_chill"]);
    let (http, log) = by_page(pages);
    let out = mood_page(&ctx("", http, "en"), &l(), id, "Chill").await;
    assert_eq!(titles(&out), ["Chill classics"]);
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[test]
fn the_fixed_mood_list_has_translated_moods_and_polish_genre_names() {
    let pl = fallback_mood_groups("pl");
    assert_eq!(pl[0].title, "Nastroje i chwile");
    assert_eq!(pl[0].items[0].title, "Spokój");
    assert_eq!(pl[1].items[0].title, "Afrykańska");
    let chill = "FEmusic_moods_and_genres_category::ggMPOg1uX1JOQWZFeDByc2Jm";
    assert_eq!(
        (
            pl[0].items[0].id.as_str(),
            pl[0].items[0].browse_id.as_str()
        ),
        (chill, chill)
    );
    assert_eq!(fallback_mood_groups("de")[1].items[0].title, "African");
    let focus = "FEmusic_moods_and_genres_category::ggMPOg1uX0NvNGNhWThMYWRh";
    assert_eq!(mood_browse_id("focus").as_deref(), Some(focus));
    assert_eq!(
        mood_browse_id("FEmusic_home::X").as_deref(),
        Some("FEmusic_home::X")
    );
    assert_eq!(mood_browse_id("nope"), None);
}

#[tokio::test]
async fn a_collection_reads_its_pages_once_each_and_names_the_album_artist() {
    let mut album = playlist_page_of(
        vec![row("aaaaaaaaaaa", "One", &[]), cont_item("c1")],
        vec![],
    );
    album["header"] = json!({ "musicResponsiveHeaderRenderer": {
        "title": text("Album"), "straplineTextOne": text("Band"),
        "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
            { "url": "https://lh3.googleusercontent.com/album=w544-h544-l90-rj", "width": 544, "height": 544 },
        ]}}},
    }});
    let rows = [
        item("aaaaaaaaaaa", "One"),
        row("bbbbbbbbbbb", "Two", &[]),
        cont_item("c2"),
    ];
    let more = json!({ "onResponseReceivedActions": [
        { "appendContinuationItemsAction": { "continuationItems": rows } }
    ]});
    // c2 nie odpowiada, więc lista jest ucięta
    let (http, log) = by_page(vec![("MPREb_x", album), ("c1", more)]);
    let mut pages = Vec::new();
    let mut seen = |p: &PlaylistLoad| pages.push(json!(p)["items"].as_array().unwrap().len());
    let load = load_items(&ctx("", http, "en"), &l(), "MPREb_x", &mut seen).await;
    let bare = json!({ "id": "MPREb_x", "type": "album", "title": "", "cover": "" });
    let shown = collection_json(&bare, &load, "Various");
    let cover = shown["items"][0]["cover"].as_str().unwrap();
    assert!(
        cover.starts_with("https://lh3.googleusercontent.com/album="),
        "{cover}"
    );
    let load = json!(load);
    assert_eq!(pages, [1, 2]);
    assert_eq!(
        (&load["status"], &load["cut"], &load["title"]),
        (&json!("ok"), &json!(true), &json!("Album"))
    );
    assert_eq!(item_ids(&load["items"]), ["aaaaaaaaaaa", "bbbbbbbbbbb"]);
    assert!(load["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|t| t["artist"] == "Band"));
    assert_eq!(log.lock().unwrap()[2].body["continuation"], "c2");
}

#[tokio::test]
async fn a_page_of_unavailable_songs_does_not_end_the_list() {
    let grey = |id: &str| {
        let mut r = item(id, "Gone");
        r["musicResponsiveListItemRenderer"]["musicItemRendererDisplayPolicy"] =
            json!("MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT");
        r
    };
    let page = |rows: Vec<Value>| {
        json!({ "onResponseReceivedActions": [
            { "appendContinuationItemsAction": { "continuationItems": rows } }
        ]})
    };
    let (http, _) = by_page(vec![
        (
            "VLPLlong",
            playlist_page_of(vec![item("aaaaaaaaaaa", "One"), cont_item("c1")], vec![]),
        ),
        (
            "c1",
            page(vec![
                grey("bbbbbbbbbbb"),
                grey("ccccccccccc"),
                cont_item("c2"),
            ]),
        ),
        ("c2", page(vec![item("ddddddddddd", "Two")])),
    ]);
    let quiet = &mut |_: &PlaylistLoad| {};
    let load = json!(load_items(&ctx("", http, "en"), &l(), "PLlong", quiet).await);
    assert_eq!(item_ids(&load["items"]), ["aaaaaaaaaaa", "ddddddddddd"]);
    assert_eq!(load["greyed"], 2);
}

#[tokio::test]
async fn an_empty_list_is_not_a_failure_and_a_mix_without_a_page_comes_from_the_queue() {
    let quiet = &mut |_: &PlaylistLoad| {};
    let empty = playlist_page_of(vec![], vec![item("ccccccccccc", "Sug")]);
    let (http, _) = by_page(vec![("VLPLempty", empty)]);
    let empty = json!(load_items(&ctx("", http, "en"), &l(), "PLempty", quiet).await);
    assert_eq!(
        empty,
        json!({ "items": [], "status": "empty", "greyed": 0 })
    );
    let (http, log) = by_page(vec![]);
    let gone = json!(load_items(&ctx("", http, "en"), &l(), "PLgone", quiet).await);
    assert_eq!(gone["status"], "failed");
    // dwie próby po dwóch kandydatów: VLPLgone i PLgone
    assert_eq!(log.lock().unwrap().len(), 4);
    let (http, log) = by_page(vec![("next", load(SONG_RADIO))]);
    let mix = json!(load_items(&ctx("", http, "en"), &l(), "RDAMVMxyz", quiet).await);
    assert_eq!(mix["status"], "ok");
    assert!(!mix["items"].as_array().unwrap().is_empty());
    assert_eq!(log.lock().unwrap()[1].body["playlistId"], "RDAMVMxyz");
}

#[test]
fn album_rows_get_the_album_artist_cover_and_id_from_the_card() {
    let card = json!({
        "id": "MPREb_x", "type": "album", "title": "Album", "artist": "Album • Band • 2015",
        "cover": "https://lh3/card", "coverSmall": "https://lh3/small", "coverLarge": "https://lh3/large",
    });
    let frame = Track {
        id: "aaaaaaaaaaa".into(),
        kind: "track",
        artist: "Various".into(),
        cover: "https://i.ytimg.com/vi/aaaaaaaaaaa/hqdefault.jpg".into(),
        cover_large: "https://lh3/own".into(),
        ..Default::default()
    };
    let guest = Track {
        id: "bbbbbbbbbbb".into(),
        kind: "track",
        artist: "Guest".into(),
        cover: "https://lh3/own".into(),
        cover_small: "https://lh3/own".into(),
        cover_large: "https://lh3/own".into(),
        album_id: Some("MPREb_y".into()),
        ..Default::default()
    };
    let out = with_collection_meta(&card, &[frame.clone(), guest.clone()], "Various");
    let a = &out[0];
    assert_eq!(a.artist, "Band");
    let covers = (
        a.cover.as_str(),
        a.cover_small.as_str(),
        a.cover_large.as_str(),
    );
    assert_eq!(
        covers,
        ("https://lh3/card", "https://lh3/small", "https://lh3/own")
    );
    assert_eq!(
        (a.album_id.as_deref(), a.album.as_deref()),
        (Some("MPREb_x"), Some("Album"))
    );
    assert_eq!(out[1], guest);
    let list =
        json!({ "id": "VLPLx", "type": "playlist", "artist": "Band", "cover": "https://lh3/card" });
    assert_eq!(
        with_collection_meta(&list, std::slice::from_ref(&frame), "Various"),
        [frame]
    );
    let episode = Track {
        artist: "Various".into(),
        show: Some(String::new()),
        ..Default::default()
    };
    assert_eq!(
        with_collection_meta(&list, &[episode], "Various")[0].artist,
        ""
    );
}

#[tokio::test]
async fn library_reads_two_pages_once_each_and_hides_playlists_changed_here() {
    let mut first = carousel(
        "Playlists",
        vec![list("VLPLlibA", "A"), list("VLPLlibB", "B")],
    );
    first["musicCarouselShelfRenderer"]["continuations"] =
        json!([{ "nextContinuationData": { "continuation": "L1" } }]);
    let second = carousel(
        "Playlists",
        vec![list("VLPLlibB", "B"), list("VLPLlibC", "C")],
    );
    let pages = vec![
        ("FEmusic_liked_playlists", list_page(json!([first]))),
        ("L1", list_page(json!([second]))),
    ];
    remember_override("playlist/delete", &json!({ "playlistId": "PLlibA" }));
    let rename = json!([{ "action": "ACTION_SET_PLAYLIST_NAME", "playlistName": "Renamed" }]);
    remember_override(
        "browse/edit_playlist",
        &json!({ "playlistId": "PLlibB", "actions": rename }),
    );
    let add = json!([{ "action": "ACTION_ADD_VIDEO", "addedVideoId": "aaaaaaaaaaa" }]);
    remember_override(
        "browse/edit_playlist",
        &json!({ "playlistId": "VLPLlibC", "actions": add }),
    );
    let quiet = &mut |_: &[Section]| {};
    let (http, _) = by_page(pages.clone());
    let out = library(&ctx(SIGNED, http, "en"), &l(), "playlists", false, quiet)
        .await
        .unwrap();
    assert_eq!(ids(&out[0].items), ["VLPLlibB", "VLPLlibC"]);
    assert_eq!(
        (
            out[0].items[0].title.as_str(),
            out[0].items[1].title.as_str()
        ),
        ("Renamed", "C")
    );
    hide_playlist("VLPLlibB", true);
    let shown = |s: Vec<Section>| {
        s[0].items
            .iter()
            .map(|i| i.title.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(native::overridden(out.clone())), ["C"]);
    hide_playlist("VLPLlibB", false);
    assert_eq!(shown(native::overridden(out)), ["Renamed", "C"]);

    let (http, log) = by_page(pages);
    let guest = library(&ctx("", http, "en"), &l(), "playlists", true, quiet).await;
    assert_eq!((guest.unwrap().len(), log.lock().unwrap().len()), (0, 0));
    let (http, _) = server(|_, _| fake::reply(401, ""));
    let gone = library(&ctx(SIGNED, http, "en"), &l(), "songs", false, quiet).await;
    assert_eq!(gone.unwrap_err(), "session expired");
    let (http, _) = by_page(vec![]);
    assert!(
        library(&ctx(SIGNED, http, "en"), &l(), "nope", false, quiet)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_library_cut_short_is_an_error_and_one_bad_page_is_read_again() {
    let page = |id: &str, next: &str| {
        let mut shelf = carousel("Songs", vec![list(id, id)]);
        shelf["musicCarouselShelfRenderer"]["continuations"] =
            json!([{ "nextContinuationData": { "continuation": next } }]);
        list_page(json!([shelf]))
    };
    let run = |fails: usize| async move {
        let tries = std::sync::atomic::AtomicUsize::new(0);
        let (http, _) = server(move |_, body| match body["continuation"].as_str() {
            None => fake::json(200, page("VLPLone", "L1")),
            Some("L1") => fake::json(200, page("VLPLtwo", "L2")),
            _ if tries.fetch_add(1, Ordering::Relaxed) < fails => fake::reply(503, ""),
            _ => fake::json(
                200,
                list_page(json!([carousel("Songs", vec![list("VLPLthree", "3")])])),
            ),
        });
        let all = |s: &[Section]| s[0].items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        let mut seen = Vec::new();
        let mut show = |s: &[Section]| seen = all(s);
        let c = ctx(SIGNED, http, "en");
        let got = library(&c, &l(), "songs", true, &mut show).await;
        (got.map(|s| all(&s)), seen)
    };
    let (got, _) = run(1).await;
    assert_eq!(got.unwrap(), ["VLPLone", "VLPLtwo", "VLPLthree"]);
    let (got, seen) = run(9).await;
    assert!(got.unwrap_err().starts_with("HTTP 503"));
    assert_eq!(seen, ["VLPLone", "VLPLtwo"]);
}

#[tokio::test]
async fn account_playlists_merge_the_library_and_its_landing_page_once_each() {
    let album = card("Album", LH3, browse_ep("MPREb_u", "MUSIC_PAGE_TYPE_ALBUM"));
    let own = carousel("Playlists", vec![list("VLPLu1", "Road"), album]);
    let landing = carousel(
        "Recent",
        vec![list("VLPLu1", "Road"), list("VLLM", "Liked music")],
    );
    let (http, _) = by_page(vec![
        ("FEmusic_liked_playlists", list_page(json!([own]))),
        ("FEmusic_library_landing", list_page(json!([landing]))),
    ]);
    let out = user_playlists(&ctx(SIGNED, http, "en"), &l())
        .await
        .unwrap();
    assert_eq!(ids(&out), ["VLPLu1", "VLLM"]);
    // awaria to nie „brak playlist”: pasek zostawia wtedy te, które widać
    let (http, _) = server(|_, _| fake::reply(500, ""));
    assert!(user_playlists(&ctx(SIGNED, http, "en"), &l())
        .await
        .is_err());
}

#[tokio::test]
async fn an_artist_page_that_fails_is_empty_instead_of_an_error() {
    let (http, _) = answering(load(ARTIST));
    let page = json!(artist_page(&ctx("", http, "en"), &l(), "UCdaft").await);
    assert_eq!(page["header"]["name"], "Daft Punk");
    assert!(!page["sections"].as_array().unwrap().is_empty());
    let (http, _) = server(|_, _| fake::reply(500, ""));
    let page = json!(artist_page(&ctx("", http, "en"), &l(), "UCdaft").await);
    assert_eq!(page, json!({ "header": null, "sections": [] }));
}

#[tokio::test]
async fn an_artist_photo_comes_from_the_page_header_alone() {
    let thumbs = |urls: &[(&str, u32, u32)]| {
        let all: Vec<Value> = urls
            .iter()
            .map(|(url, w, h)| json!({ "url": url, "width": w, "height": h }))
            .collect();
        json!({ "musicThumbnailRenderer": { "thumbnail": { "thumbnails": all } } })
    };
    let photo = |header: Value| async move {
        let (http, log) = answering(json!({ "header": header }));
        let got = photo_of(&ctx("", http, "en"), "UC9lana").await.unwrap();
        let sent = log.lock().unwrap();
        assert_eq!(sent[0].body["browseId"], "UC9lana");
        let mask = sent[0].header("x-goog-fieldmask").unwrap();
        assert!(mask.split(',').all(|f| f.starts_with("header.")), "{mask}");
        got
    };
    // tak odpowiada strona 9Lana: szeroki kadr tego samego zdjęcia, które YouTube Music daje w kółku
    let at = |size: &str| format!("https://yt3.googleusercontent.com/9l={size}-l90-rj-dcX");
    let (small, big) = (at("w540-h225"), at("w1557-h648"));
    let wide = thumbs(&[(small.as_str(), 540, 225), (big.as_str(), 1557, 648)]);
    let artist = photo(json!({ "musicImmersiveHeaderRenderer": { "thumbnail": wide } })).await;
    assert_eq!(artist["coverSmall"], at("w120-h120"));
    assert_eq!(artist["cover"], at("w226-h226"));
    assert_eq!(artist["coverLarge"], at("w544-h544"));
    // zwykły kanał ma w tle inny obraz niż w awatarze
    let face = "https://yt3.googleusercontent.com/me=w544-c-h544-k-no";
    let own = json!({ "musicVisualHeaderRenderer": { "foregroundThumbnail": thumbs(&[(face, 544, 544)]) } });
    assert_eq!(photo(own).await["cover"], face);
    assert_eq!(photo(json!({})).await, Value::Null);
    let (http, _) = server(|_, _| fake::reply(500, ""));
    assert!(photo_of(&ctx("", http, "en"), "UCx").await.is_err());
}

#[test]
fn an_artist_subpage_keeps_the_visitor_of_its_artist_page() {
    let more = |id: &str, params: Option<&str>| Section {
        title: "x".into(),
        more: Some(More {
            browse_id: id.into(),
            params: params.map(String::from),
        }),
        ..Default::default()
    };
    remember_visitor(&[more("UCvis", Some("P1")), more("VLPLvis", None)], "V1");
    assert_eq!(visitor_for("UCvis::P1").as_deref(), Some("V1"));
    assert_eq!(visitor_for("VLPLvis"), None);
    remember_visitor(&[more("UCvis", Some("P1"))], "V2");
    assert_eq!(visitor_for("UCvis::P1").as_deref(), Some("V2"));
}

#[test]
fn followed_artists_are_channels_once_each_and_a_lone_untitled_grid_takes_the_page_name() {
    let a = |id: &str, kind: &str, title: &str| json!({ "id": id, "type": kind, "title": title });
    let all = [
        a("UC1", "artist", "One"),
        a("UC2", "artist", "Two"),
        a("MPREb_1", "album", "X"),
        a("UC1", "artist", "One again"),
        a("FEx", "artist", "Bad"),
    ];
    let want = json!([{ "id": "UC1", "name": "One again" }, { "id": "UC2", "name": "Two" }]);
    assert_eq!(json!(followed(all.iter())), want);
    let grid = vec![shelf("Discover", &["a"])];
    assert_eq!(
        titles(&retitled(grid.clone(), "Discover", "Live")),
        ["Live"]
    );
    let two = [grid, vec![shelf("More", &[])]].concat();
    assert_eq!(
        titles(&retitled(two, "Discover", "Live")),
        ["Discover", "More"]
    );
}
