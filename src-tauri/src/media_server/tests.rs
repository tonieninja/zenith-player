use super::*;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

type Q = Query<HashMap<String, String>>;

/// Sekunda ciszy z jednym tonem: prawdziwy FLAC 24/96, jaki leży na serwerze.
fn flac() -> Vec<u8> {
    use flacenc::{component::BitRepr, error::Verify};
    let samples: Vec<i32> = (0..96_000)
        .flat_map(|i| [((i as f64 * 0.03).sin() * 4_000_000.0) as i32; 2])
        .collect();
    let cfg = flacenc::config::Encoder::default().into_verified().unwrap();
    let src = flacenc::source::MemSource::from_samples(&samples, 2, 24, 96_000);
    let stream = flacenc::encode_with_fixed_block_size(&cfg, src, cfg.block_size).unwrap();
    let mut out = flacenc::bitsink::ByteSink::new();
    stream.write(&mut out).unwrap();
    out.as_slice().to_vec()
}

struct Shop {
    file: Vec<u8>,
    plays: AtomicU32,
}

fn slice(all: &[u8], headers: &HeaderMap) -> Response {
    let from: Option<usize> = headers
        .get(header::RANGE)
        .and_then(|r| r.to_str().ok()?.strip_prefix("bytes=")?.split('-').next())
        .and_then(|n| n.parse().ok());
    let kind = [(header::CONTENT_TYPE, "audio/flac")];
    match from {
        None => (kind, all.to_vec()).into_response(),
        Some(a) => {
            let span = format!("bytes {a}-{}/{}", all.len() - 1, all.len());
            let head = [(header::CONTENT_RANGE, span)];
            (
                StatusCode::PARTIAL_CONTENT,
                kind,
                head,
                all[a.min(all.len())..].to_vec(),
            )
                .into_response()
        }
    }
}

async fn subsonic(
    State(shop): State<Arc<Shop>>,
    Path(method): Path<String>,
    Query(q): Q,
    headers: HeaderMap,
) -> Response {
    let ok = |mut v: Value| {
        v["status"] = "ok".into();
        v["type"] = "navidrome".into();
        v["serverVersion"] = "0.55.2 (a057a680)".into();
        Json(json!({ "subsonic-response": v })).into_response()
    };
    let fail = |code: u32, m: &str| {
        let e = json!({ "status": "failed", "error": { "code": code, "message": m } });
        Json(json!({ "subsonic-response": e })).into_response()
    };
    let is = |k: &str, v: &str| q.get(k).is_some_and(|x| x == v);
    // md5("sekret" + sól), jak każe protokół; samego hasła nie ma w żadnym zapytaniu
    let signed = q.get("s").is_some_and(|s| {
        use md5::{Digest, Md5};
        let sum = Md5::digest(format!("sekret{s}"));
        let want: String = sum.iter().map(|b| format!("{b:02x}")).collect();
        is("t", &want) && is("u", "ala")
    });
    assert!(!q.values().any(|v| v.contains("sekret")));
    if !signed && !is("apiKey", "klucz") {
        return fail(40, "Wrong username or password");
    }
    let song = json!({
        "id": "so-1", "title": "Hello", "artist": "Adele", "album": "25", "albumId": "al-1",
        "artistId": "ar-1", "coverArt": "mf-1", "duration": 295, "suffix": "flac",
        "bitDepth": 24, "samplingRate": 96000, "bitRate": 2900,
    });
    match method.trim_end_matches(".view") {
        "ping" => ok(json!({})),
        "getAlbumList2" if is("offset", "0") => ok(
            json!({ "albumList2": { "album": [{ "id": "al-1", "name": "25", "artist": "Adele" }] } }),
        ),
        "getAlbumList2" => ok(json!({ "albumList2": {} })),
        // stare serwery oddają jedyną pozycję bez tablicy
        "getArtists" => {
            ok(json!({ "artists": { "index": { "artist": { "id": 7, "name": "Adele" } } } }))
        }
        "getPlaylists" => {
            ok(json!({ "playlists": { "playlist": [{ "id": "p", "name": "Moja" }] } }))
        }
        "getAlbum" => ok(json!({ "album": { "song": [song] } })),
        "getArtist" => ok(json!({ "artist": { "album": [{ "id": "al-1" }, { "id": "al-2" }] } })),
        "getPlaylist" => ok(json!({ "playlist": { "entry": [song, song] } })),
        "getStarred2" => ok(json!({ "starred2": { "song": [song] } })),
        "search3" => ok(json!({ "searchResult3": {
            "song": [song], "album": [{ "id": "al-1", "name": "25" }], "artist": [{ "id": "ar-1", "name": "Adele" }],
        } })),
        "scrobble" => {
            shop.plays.fetch_add(1, Ordering::SeqCst);
            ok(json!({}))
        }
        "stream" if is("format", "raw") => slice(&shop.file, &headers),
        _ => fail(70, "not found"),
    }
}

async fn serve(app: Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await });
    url
}

fn shop() -> Arc<Shop> {
    Arc::new(Shop {
        file: flac(),
        plays: AtomicU32::new(0),
    })
}

#[tokio::test]
async fn an_opensubsonic_library_lists_searches_and_plays_the_original_file() {
    let shop = shop();
    let app = Router::new()
        .route("/muza/rest/{method}", get(subsonic))
        .with_state(shop.clone());
    let url = format!("{}/muza", serve(app).await);
    let bad = super::subsonic::login(&url, "ala", "zle").await;
    assert_eq!(bad.err().as_deref(), Some("login"));
    let key = super::subsonic::login(&url, "", "klucz").await.unwrap();
    assert_eq!(key.name, "Navidrome 0.55.2");
    let c = super::subsonic::login(&url, "ala", "sekret").await.unwrap();
    let saved = serde_json::to_string(&c).unwrap();
    assert!(!saved.contains("sekret"), "{saved}");

    let albums = super::subsonic::browse(&c, "albums", 0).await.unwrap();
    assert_eq!(albums[0]["id"], "srv:album:al-1");
    assert_eq!(albums[0]["cover"], "");
    let artists = super::subsonic::browse(&c, "artists", 0).await.unwrap();
    assert_eq!(artists[0]["id"], "srv:artist:7");
    let lists = super::subsonic::browse(&c, "playlists", 0).await.unwrap();
    assert_eq!(lists[0]["title"], "Moja");
    for (kind, n) in [("album", 1), ("playlist", 2), ("artist", 2)] {
        assert_eq!(
            super::subsonic::songs(&c, kind, "x").await.unwrap().len(),
            n,
            "{kind}"
        );
    }
    let (songs, cards) = super::subsonic::search(&c, "hello", 5, 5).await.unwrap();
    assert_eq!(cards.len(), 2);
    let s = &songs[0];
    let t = s.track();
    assert!(is_server_id(t["id"].as_str().unwrap()));
    assert_eq!(t["albumId"], "srv:album:al-1");
    assert_eq!(super::subsonic::starred(&c).await.unwrap(), songs);

    let part = open_song(&c, s, Some("bytes=100-")).await.unwrap();
    assert_eq!(part.status().as_u16(), 206);
    assert_eq!(part.bytes().await.unwrap(), shop.file[100..]);
    let whole = open_song(&c, s, None).await.unwrap().bytes().await.unwrap();
    assert_eq!(whole, shop.file);
    // odmowa Subsonica ma kod 200 i JSON w środku; nie może uchodzić za plik
    let odd = Song {
        suffix: "ape".into(),
        ..s.clone()
    };
    assert_eq!(open_song(&c, &odd, None).await.unwrap_err(), "unsupported");

    let want = crate::spotify_api::Song {
        title: "Hello (Official Video)".into(),
        artist: "Adele".into(),
        duration_sec: Some(296.0),
    };
    let found = lossless::ask(&c, &want).await.unwrap();
    assert_eq!(found.as_ref(), Some(s));
    super::subsonic::report(&c, "so-1", true, 5).await.unwrap();
    assert_eq!(shop.plays.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn jellyfin_signs_in_with_a_password_and_keeps_only_the_token() {
    let song = json!({
        "Id": "a1", "Type": "Audio", "Name": "Hello", "Artists": ["Adele"], "Album": "25", "AlbumId": "b2",
        "AlbumPrimaryImageTag": "x", "RunTimeTicks": 2_950_000_000u64,
        "MediaSources": [{ "Container": "flac", "Bitrate": 2_900_000, "MediaStreams": [
            { "Type": "EmbeddedImage" }, { "Type": "Audio", "Codec": "flac", "BitDepth": 24, "SampleRate": 96000 },
        ] }],
    });
    let list = json!({ "Items": [song, { "Id": "b2", "Type": "MusicAlbum", "Name": "25", "AlbumArtist": "Adele" }] });
    let signed = |h: &HeaderMap| {
        h.get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| {
                v.starts_with("MediaBrowser Client=\"Zenith\"") && v.contains("Token=\"tok\"")
            })
    };
    let file = flac();
    let sent = file.clone();
    let app = Router::new()
        .route(
            "/System/Info/Public",
            get(|| async {
                Json(json!({ "Id": "s", "ProductName": "Jellyfin Server", "Version": "10.10.3" }))
            }),
        )
        .route(
            "/Users/AuthenticateByName",
            post(|Json(b): Json<Value>| async move {
                match b["Pw"] == "sekret" {
                    true => Json(json!({ "AccessToken": "tok", "User": { "Id": "u1" } }))
                        .into_response(),
                    false => StatusCode::UNAUTHORIZED.into_response(),
                }
            }),
        )
        .route(
            "/Items",
            get(move |h: HeaderMap, Query(q): Q| async move {
                match signed(&h) && q["userId"] == "u1" {
                    true => Json(list).into_response(),
                    false => StatusCode::UNAUTHORIZED.into_response(),
                }
            }),
        )
        .route(
            "/Audio/a1/stream",
            get(move |h: HeaderMap, Query(q): Q| async move {
                assert_eq!(q["static"], "true");
                slice(&sent, &h)
            }),
        );
    let url = serve(app).await;
    // /rest daje tu 404, więc `connect` przechodzi do Jellyfin
    let e = super::subsonic::login(&url, "ala", "sekret").await.err();
    assert_eq!(e.as_deref(), Some("http 404"));
    let bad = super::jellyfin::login(&url, "ala", "zle").await.err();
    assert_eq!(bad.as_deref(), Some("login"));
    let c = super::jellyfin::login(&url, "ala", "sekret").await.unwrap();
    assert_eq!(c.name, "Jellyfin 10.10.3");
    assert!(!serde_json::to_string(&c).unwrap().contains("sekret"));
    let (songs, cards) = super::jellyfin::search(&c, "hello", 5, 5).await.unwrap();
    let s = &songs[0];
    assert_eq!(
        (s.suffix.as_str(), s.bits, s.rate, s.secs),
        ("flac", 24, 96_000, 295.0)
    );
    assert_eq!(
        (s.cover.as_str(), cards[0]["artist"].as_str()),
        ("b2", Some("Adele"))
    );
    let got = open_song(&c, s, Some("bytes=7-")).await.unwrap();
    assert_eq!(got.bytes().await.unwrap(), file[7..]);
}

#[tokio::test]
async fn a_plex_library_opens_with_a_token_and_plays_the_original_file() {
    let song = json!({
        "ratingKey": "41", "type": "track", "title": "Hello", "grandparentTitle": "Adele", "parentTitle": "25",
        "parentRatingKey": "40", "grandparentRatingKey": "39", "parentThumb": "/library/metadata/40/thumb/9",
        "duration": 295_000,
        "Media": [{ "container": "flac", "audioCodec": "flac", "bitrate": 2900, "Part": [{
            "key": "/library/parts/7/9/file.flac",
            "Stream": [{ "streamType": 2, "bitDepth": 24, "samplingRate": 96000 }],
        }] }],
    });
    let album =
        json!({ "ratingKey": "40", "type": "album", "title": "25", "parentTitle": "Adele" });
    let box_of = |k: &str, v: Value| Json(json!({ "MediaContainer": { k: v } }));
    let hubs =
        json!([{ "type": "track", "Metadata": [song] }, { "type": "album", "Metadata": [album] }]);
    let (found, children) = (box_of("Hub", hubs), box_of("Metadata", json!([song])));
    let file = flac();
    let sent = file.clone();
    let signed = |h: &HeaderMap| h.get("x-plex-token").is_some_and(|t| t == "tok");
    let guard = move |h: HeaderMap, r: axum::extract::Request, next: axum::middleware::Next| async move {
        match signed(&h) || r.uri().path() == "/identity" {
            true => next.run(r).await,
            false => StatusCode::UNAUTHORIZED.into_response(),
        }
    };
    let who = json!({ "MediaContainer": { "machineIdentifier": "m1", "version": "1.41.0.8994-f2c27da23" } });
    let app = Router::new()
        .route("/identity", get(|| async { Json(who) }))
        .route("/library/sections", get(|| async { Json(json!({})) }))
        .route("/hubs/search", get(|| async { found }))
        .route("/library/metadata/40/children", get(|| async { children }))
        .route(
            "/library/parts/7/9/file.flac",
            get(move |h: HeaderMap| async move { slice(&sent, &h) }),
        )
        .layer(axum::middleware::from_fn(guard));
    let url = serve(app).await;
    let server = super::plex::here(&url).await.unwrap();
    let bad = super::plex::login(&url, "", "zle", server.clone())
        .await
        .err();
    assert_eq!(bad.as_deref(), Some("login"));
    let c = super::plex::login(&url, "", "tok", server).await.unwrap();
    assert_eq!(c.name, "Plex 1.41.0.8994");
    let (songs, cards) = super::plex::search(&c, "hello", 5, 5).await.unwrap();
    let s = &songs[0];
    assert_eq!((s.suffix.as_str(), s.bits, s.secs), ("flac", 24, 295.0));
    assert_eq!(
        (s.artist.as_str(), &cards[0]["artist"]),
        ("Adele", &json!("Adele"))
    );
    assert_eq!(super::plex::songs(&c, "album", "40").await.unwrap(), songs);
    assert!(super::plex::songs(&c, "album", "40/../1").await.is_err());
    assert!(super::plex::cover(&c, "http://evil.example/x", 90).is_err());
    let got = open_song(&c, s, Some("bytes=7-")).await.unwrap();
    assert_eq!(got.bytes().await.unwrap(), file[7..]);
}

#[test]
fn addresses_get_a_scheme_that_fits_the_place() {
    for (raw, want) in [
        ("192.168.1.5:4533/", Some("http://192.168.1.5:4533")),
        (" nas:4533 ", Some("http://nas:4533")),
        ("music.example.com", Some("https://music.example.com")),
        (
            "http://music.example.com/rest/",
            Some("http://music.example.com"),
        ),
        ("https://x.pl/muza/?a=1#b", Some("https://x.pl/muza")),
        ("https://ala:kot@x.pl", None),
        ("ftp://x.pl", None),
        ("", None),
    ] {
        assert_eq!(address(raw).as_deref(), want, "{raw}");
    }
    assert!(exposed("http://music.example.com"));
    let bandcamp = Some(BANDCAMP);
    for raw in ["bandcamp.com", "https://bandcamp.com/api/subsonic/rest/"] {
        assert_eq!(address(raw).as_deref(), bandcamp);
    }
    assert!(!exposed("http://192.168.1.5:4533") && !exposed("https://music.example.com"));
}

#[test]
fn songs_come_back_from_the_database_by_our_id() {
    let c = Connection::open_in_memory().unwrap();
    migrate(&c);
    let s = Song {
        sid: "so-1".into(),
        title: "Hello".into(),
        suffix: "flac".into(),
        ..Song::default()
    };
    remember_in(&c, std::slice::from_ref(&s)).unwrap();
    remember_in(&c, std::slice::from_ref(&s)).unwrap();
    assert_eq!(recall_in(&c, &s.id()).unwrap(), Some(s));
    assert_eq!(recall_in(&c, "AAAAAAAAAAS").unwrap(), None);
}

/// Drugi serwer ma własne id, a pierwszy zostaje przy tych, które leżą już w kolekcjach.
#[test]
fn a_second_server_never_answers_for_the_first() {
    let of = |url: &str, extra| Conn {
        kind: Kind::Subsonic,
        url: url.into(),
        user: "ala".into(),
        salt: String::new(),
        token: String::new(),
        user_id: String::new(),
        name: String::new(),
        extra,
    };
    let (one, two) = (
        of("https://a.example", false),
        of("https://b.example", true),
    );
    let song = Song {
        sid: "7".into(),
        album_id: "al:1".into(),
        ..Song::default()
    };
    assert_eq!(one.mark_song(song.clone()), song);
    let sold = Song {
        suffix: "flac".into(),
        bits: 24,
        ..song.clone()
    };
    assert!(sold.lossless() && !of(BANDCAMP, true).mark_song(sold).lossless());
    let far = two.mark_song(song.clone());
    assert_ne!(far.id(), song.id());
    assert_eq!((far.artist_id.as_str(), far.cover.as_str()), ("", ""));
    let marked = two.mark_card(card("album", "al:1", "T", "", "c"));
    assert_eq!(marked["id"], format!("srv:album:{}", far.album_id));
    let raw = card("album", "al:1", "T", "", "");
    assert_eq!(one.mark_card(raw.clone()), raw);

    // stary plik z jednym logowaniem nie zna pola `extra`
    let mut old = serde_json::to_value(&one).unwrap();
    old.as_object_mut().unwrap().remove("extra");
    assert!(matches!(serde_json::from_value(old), Ok(Saved::One(c)) if !c.extra));
    let both = serde_json::to_string(&[&one, &two]).unwrap();
    assert!(matches!(serde_json::from_str(&both), Ok(Saved::Many(c)) if c[1].extra));

    let find = |all: &[Arc<Conn>], sid: &str| {
        owner_in(all, sid).map(|(c, id)| (c.url.clone(), id.to_string()))
    };
    let all = [Arc::new(one), Arc::new(two)];
    let is = |url: &str, id: &str| Some((url.to_string(), id.to_string()));
    assert_eq!(find(&all, "7"), is("https://a.example", "7"));
    assert_eq!(find(&all, &far.sid), is("https://b.example", "7"));
    assert_eq!(find(&all, &far.album_id), is("https://b.example", "al:1"));
    assert_eq!(find(&all[1..], "7"), is("https://b.example", "7"));
    assert_eq!(find(&all[..1], &far.sid), None);
}

#[test]
fn only_files_the_decoder_opens_are_asked_for_untouched() {
    let s = |suffix: &str, kbps| Song {
        suffix: suffix.into(),
        kbps,
        ..Song::default()
    };
    assert!(s("flac", 2900).playable() && s("m4a", 256).playable() && s("opus", 128).playable());
    assert!(s("m4a", 1000).lossless() && s("alac", 0).playable() && !s("m4a", 256).lossless());
    assert!(!s("ape", 800).playable() && !s("dsf", 5600).playable());
}

/// Publiczny serwer pokazowy Navidrome, konto demo.
#[tokio::test]
#[ignore = "talks to demo.navidrome.org"]
async fn the_navidrome_demo_plays() {
    let c = super::subsonic::login("https://demo.navidrome.org", "demo", "demo")
        .await
        .unwrap();
    println!("{}", c.name);
    let albums = super::subsonic::browse(&c, "albums", 0).await.unwrap();
    println!("{} albums, first {}", albums.len(), albums[0]);
    for what in ["artists", "playlists"] {
        let got = super::subsonic::browse(&c, what, 0).await.unwrap();
        println!("{} {what}", got.len());
    }
    let sid = albums[0]["id"]
        .as_str()
        .unwrap()
        .rsplit(':')
        .next()
        .unwrap();
    let songs = super::subsonic::songs(&c, "album", sid).await.unwrap();
    println!("{:?}", songs[0]);
    let r = open_song(&c, &songs[0], Some("bytes=1000-1999"))
        .await
        .unwrap();
    println!("{} {:?}", r.status(), r.headers().get("content-range"));
    assert_eq!(r.bytes().await.unwrap().len(), 1000);
    let cover = send(super::subsonic::cover(&c, &songs[0].cover, 300).unwrap());
    let img = cover.await.unwrap().bytes().await.unwrap();
    assert!(image::load_from_memory(&img).unwrap().width() <= 300);
    let (found, _) = super::subsonic::search(&c, &songs[0].title, 20, 20)
        .await
        .unwrap();
    assert!(found.iter().any(|s| s.sid == songs[0].sid));
    super::subsonic::starred(&c).await.unwrap();
}

/// Publiczny serwer pokazowy Jellyfina, konto demo bez hasła.
#[tokio::test]
#[ignore = "talks to demo.jellyfin.org"]
async fn the_jellyfin_demo_plays() {
    let c = super::jellyfin::login("https://demo.jellyfin.org/stable", "demo", "")
        .await
        .unwrap();
    println!("{}", c.name);
    let albums = super::jellyfin::browse(&c, "albums", 0).await.unwrap();
    println!("{} albums, first {}", albums.len(), albums[0]);
    for what in ["artists", "playlists"] {
        let got = super::jellyfin::browse(&c, what, 0).await.unwrap();
        println!("{} {what}", got.len());
    }
    let sid = |v: &Value| {
        v["id"]
            .as_str()
            .unwrap()
            .rsplit(':')
            .next()
            .unwrap()
            .to_string()
    };
    let songs = super::jellyfin::songs(&c, "album", &sid(&albums[0]))
        .await
        .unwrap();
    println!("{:?}", songs[0]);
    // ani Plex, ani OpenSubsonic, więc `connect` trafia do Jellyfin
    let url = "https://demo.jellyfin.org/stable";
    assert!(super::plex::here(url).await.is_none());
    let e = super::subsonic::login(url, "demo", "").await.err().unwrap();
    assert!(e == "unsupported" || e.starts_with("http "), "{e}");
    let by = super::jellyfin::songs(&c, "artist", &songs[0].artist_id)
        .await
        .unwrap();
    assert!(by.iter().any(|s| s.sid == songs[0].sid));
    let word = songs[0].title.split(' ').next().unwrap();
    let (found, cards) = super::jellyfin::search(&c, word, 20, 20).await.unwrap();
    println!("{word}: {} songs, {} cards", found.len(), cards.len());
    assert!(found.iter().any(|s| s.sid == songs[0].sid) && !cards.is_empty());
    for list in super::jellyfin::browse(&c, "playlists", 0).await.unwrap() {
        let got = super::jellyfin::songs(&c, "playlist", &sid(&list)).await;
        println!("{}: {} songs", list["title"], got.unwrap().len());
    }
    let cover = albums
        .iter()
        .find_map(|a| a["cover"].as_str()?.strip_prefix(COVER));
    let req = super::jellyfin::cover(&c, cover.unwrap(), 300).unwrap();
    let img = send(req).await.unwrap().bytes().await.unwrap();
    assert!(image::load_from_memory(&img).unwrap().width() <= 300);
    super::jellyfin::ping(&c).await.unwrap();
    super::jellyfin::starred(&c).await.unwrap();
    for done in [false, true] {
        super::jellyfin::report(&c, &songs[0], done).await.unwrap();
    }
    let r = open_song(&c, &songs[0], Some("bytes=1000-1999"))
        .await
        .unwrap();
    println!("{} {:?}", r.status(), r.headers().get("content-range"));
    assert_eq!(r.bytes().await.unwrap().len(), 1000);
}
