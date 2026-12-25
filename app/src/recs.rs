// Półki z tego komputera i „Dla ciebie”: własne miksy, polecane z odsłuchów i wybór dnia.
use crate::covers::{self, Size};
use crate::ui::{AppWindow, Nav};
use serde_json::{json, Value};
use slint::ComponentHandle;
use std::collections::{HashMap, HashSet, VecDeque};
use unicode_normalization::UnicodeNormalization;
use zenith_player_lib::{self as zp, filters, innertube};

const ALBUMS_PARAMS: &str = "EgWKAQIYAWoKEAMQBBAJEAoQBQ==";
const VIDEOS_PARAMS: &str = "EgWKAQIQAWoKEAMQBBAJEAoQBQ==";
/// Poniżej tylu odsłuchań z 90 dni gust jest jeszcze zgadywaniem.
const MIN_TASTE_PLAYS: i64 = 15;
/// Najwięcej wykonawców w jednym radiu.
pub const MAX_SEEDS: usize = 8;
const RADIO_SONGS: usize = 50;
// udział wybranych wykonawców i ile utworów może mieć każdy inny
const VARIETY: [(f64, usize); 3] = [(0.75, 4), (0.4, 2), (0.15, 1)];
// miks, tytuł i dopisek; pusty dopisek liczy się z daty
const MIXES: [(&str, &str, &str); 4] = [
    ("day", "mixDay", ""),
    ("repeat", "mixRepeat", "mixRepeatAbout"),
    ("forgotten", "mixForgotten", "mixForgottenAbout"),
    ("year", "mixYear", ""),
];

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

fn list(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

async fn blocking<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    zp::rt::spawn_blocking(f).await.ok()
}

fn taste() -> Value {
    serde_json::to_value(zp::taste_profile()).unwrap_or_default()
}

/// Od tylu odsłuchań „Dla ciebie” i podsumowanie mają z czego powstać.
pub fn check_taste(w: &AppWindow) {
    if w.global::<Nav>().get_has_taste() {
        return;
    }
    let task = zp::rt::spawn_blocking(|| taste()["plays"].as_i64().unwrap_or(0) >= MIN_TASTE_PLAYS);
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        if let (Ok(true), Some(w)) = (task.await, weak.upgrade()) {
            w.global::<Nav>().set_has_taste(true);
        }
    });
}

/// Półka miksów z samej historii, None przy zbyt krótkiej. Czyta bazę, więc poza wątkiem okna.
pub fn own_mix_shelf() -> Option<Value> {
    let mixes = serde_json::to_value(zp::own_mixes().ok()?).ok()?;
    mix_shelf(&mixes, zp::today_local().ok()?, &innertube::native_lang())
}

fn mix_shelf(mixes: &Value, (y, m, d): (i32, u32, u32), lang: &str) -> Option<Value> {
    let part = ["mixMorning", "mixAfternoon", "mixEvening", "mixNight"][mixes["part"].as_u64().unwrap_or(0).min(3) as usize];
    let mut used: HashSet<String> = HashSet::new();
    let items: Vec<Value> = MIXES
        .iter()
        .filter(|(k, _, _)| mixes[k].as_array().is_some_and(|l| !l.is_empty()))
        .map(|(k, title, about)| {
            // ten sam przebój bywa pierwszy w kilku miksach, a kafelki mają się różnić
            let covers: Vec<String> = list(&mixes[k]).iter().map(|t| covers::url(t, Size::Big)).collect();
            let cover = covers.iter().find(|c| !used.contains(*c)).unwrap_or(&covers[0]).clone();
            used.insert(cover.clone());
            let artist = match *k {
                "day" => format!("{}, {}", crate::ago::weekday(y, m, d, lang), tr(part)),
                "year" => crate::ago::month_year(y - 1, m, lang),
                _ => tr(about),
            };
            // `cover` z miniaturą filmu zrobiłoby z kafelka szeroki kadr, a to zwykła kwadratowa okładka
            json!({ "id": format!("mix:{k}"), "type": "playlist", "title": tr(title), "artist": artist, "cover": "", "coverLarge": cover })
        })
        .collect();
    (!items.is_empty()).then(|| json!({ "id": crate::home::MIXES_SHELF, "title": tr("ownMixes"), "items": items }))
}

/// collection_native razem z listami `mix:…`, których YouTube Music nie zna.
pub async fn collection(card: Value, mut on_page: impl FnMut(Value) + Send) -> Result<Value, String> {
    let id = s(&card, "id").to_string();
    if zp::spotify_catalog::is_id(&id) {
        return zp::spotify_catalog::collection(&id, on_page).await;
    }
    if id.starts_with(zp::media_server::PAGE) {
        return zp::media_server::collection(&id).await;
    }
    if id.starts_with(zp::LOCAL_PAGE) {
        let rows = blocking(move || zp::local_page(&id)).await.ok_or("local page")??;
        let rows = serde_json::to_value(rows).map_err(|e| e.to_string())?;
        let items: Vec<Value> = list(&rows).iter().map(crate::library::local_track).collect();
        return Ok(json!({ "status": if items.is_empty() { "empty" } else { "ok" }, "items": items }));
    }
    // własna kolekcja z tego komputera, np. przypięta do paska, tag albo „Wszystkie zapisane”
    if id == "all" || ["lib:", "tag:"].iter().any(|p| id.starts_with(p)) {
        let items = crate::library::tracks_of(&id).await.unwrap_or_default();
        return Ok(json!({ "status": if items.is_empty() { "empty" } else { "ok" }, "items": items }));
    }
    if !id.starts_with("mix:") {
        let name = format!("list:{id}");
        // bez sieci kopia od razu, a nie dopiero po kilku sekundach prób
        if crate::net::offline() {
            if let Some(mut v) = zp::kept::load(&name).await {
                v["copy"] = true.into();
                return Ok(v);
            }
        }
        // utwory albumu się nie zmieniają, więc otwarty już kiedyś jest od razu, a sieć go tylko odświeża
        if id.starts_with("MPREb") {
            if let Some(v) = zp::kept::load(&name).await {
                on_page(v);
            }
        }
        let place = zp::kept::place(&name);
        let got = innertube::collection_native(card, on_page).await;
        let whole = |v: &Value| v["cut"] != true && !list(&v["items"]).is_empty();
        let (mut got, copy) = zp::kept::or_last(&place, got, whole).await;
        if let (true, Ok(v)) = (copy, &mut got) {
            v["copy"] = true.into();
        }
        return got;
    }
    let items = match id.strip_prefix("mix:radio:") {
        Some(radio) => artist_radio(radio).await,
        None => {
            let mixes = blocking(zp::own_mixes).await.ok_or("own mixes")??;
            let mixes = serde_json::to_value(mixes).map_err(|e| e.to_string())?;
            list(&mixes[&id[4..]]).iter().map(crate::library::lib_track).collect()
        }
    };
    Ok(json!({ "status": if items.is_empty() { "empty" } else { "ok" }, "items": items }))
}

/// To samo dla otwieranej strony: playlista z ostatniego razu jest od razu, a sieć ją tylko odświeża.
pub async fn opened(card: Value, mut on_page: impl FnMut(Value) + Send) -> Result<Value, String> {
    let id = s(&card, "id").to_string();
    // album pokazuje tak `collection`, a miks przy każdym pytaniu jest inny
    let changes = innertube::is_generated_mix_id(&id) && !id.contains("RDCLAK");
    let last = match changes || id.starts_with("MPREb") || crate::net::offline() {
        true => None,
        false => zp::kept::load(&format!("list:{id}")).await,
    };
    let Some(last) = last else { return collection(card, on_page).await };
    on_page(last);
    // kolejne strony dopisałyby się do starej listy, więc czeka ona na całą nową
    collection(card, |_| {}).await
}

/// `known`: 0 znane, 1 po trochu, 2 tylko nowe; `varied`: od 0 (wybrani) do 2 (wielu różnych).
pub fn radio_id(seeds: &[String], known: usize, varied: usize) -> String {
    format!("mix:radio:{known}{varied}:{}", seeds.join(","))
}

fn radio_parts(id: &str) -> Option<(usize, usize, Vec<String>)> {
    let (tune, seeds) = id.split_once(':')?;
    let mut n = tune.chars().map(|c| c.to_digit(10).unwrap_or(1).min(2) as usize);
    Some((n.next()?, n.next()?, seeds.split(',').filter(|x| !x.is_empty()).map(str::to_string).collect()))
}

async fn songs(from: Value) -> Vec<Value> {
    let Some(id) = from.as_str().map(str::to_string) else { return Vec::new() };
    let page = innertube::playlist_first_native(id).await.unwrap_or_default();
    list(&page).into_iter().filter(|t| t["type"] == "track").collect()
}

async fn artist_radio(id: &str) -> Vec<Value> {
    let Some((known, varied, seeds)) = radio_parts(id) else { return Vec::new() };
    let jobs: Vec<_> = seeds
        .iter()
        .map(|seed| {
            let seed = seed.clone();
            zp::rt::spawn(async move {
                let page = innertube::artist_native(seed).await.unwrap_or_default();
                let radio = zp::rt::spawn(songs(page["header"]["radioId"].clone()));
                (songs(page["header"]["songsId"].clone()).await, radio.await.unwrap_or_default())
            })
        })
        .collect();
    let (mut own, mut similar) = (Vec::new(), Vec::new());
    for job in jobs {
        let (mut top, radio) = job.await.unwrap_or_default();
        let (mine, other) = radio.into_iter().partition(|t| seeds.iter().any(|x| x == s(t, "artistId")));
        top.truncate(60);
        top.extend::<Vec<Value>>(mine);
        own.push(crate::play::smart_shuffle(top));
        similar.push(crate::play::smart_shuffle(other));
    }
    let all: Vec<zp::Cand> = own.iter().chain(&similar).flatten().map(cand).collect();
    let ids: Vec<String> = all.iter().map(|c| c.id.clone()).collect();
    let plays = blocking(move || zp::db_own_plays(all)).await.and_then(Result::ok).unwrap_or_default();
    let heard: HashSet<String> = ids.into_iter().zip(plays).filter(|(_, p)| p.plays > 0).map(|(id, _)| id).collect();
    pick_radio(&own, &similar, known, varied, |t| heard.contains(s(t, "id")))
}

fn cand(t: &Value) -> zp::Cand {
    let s = |k: &str| s(t, k).to_string();
    zp::Cand { id: s("id"), title: s("title"), artist: s("artist") }
}

/// Po kolei z każdej listy, żeby jeden wykonawca nie zajął całej półki.
fn interleave(lists: &[Vec<Value>], limit: usize) -> Vec<Value> {
    let mut seen = HashSet::new();
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    (0..longest)
        .flat_map(|i| lists.iter().filter_map(move |l| l.get(i)))
        .filter(|t| seen.insert(s(t, "id").to_string()))
        .take(limit)
        .cloned()
        .collect()
}

fn pick_radio(own: &[Vec<Value>], similar: &[Vec<Value>], known: usize, varied: usize, heard: impl Fn(&Value) -> bool) -> Vec<Value> {
    let (share, others) = VARIETY[varied];
    let mut mine: VecDeque<Value> = interleave(own, usize::MAX).into_iter().filter(|t| known < 2 || !heard(t)).collect();
    let mut per_artist: HashMap<String, usize> = HashMap::new();
    let mut rest: VecDeque<Value> = interleave(similar, usize::MAX)
        .into_iter()
        .filter(|t| {
            if known != 1 && heard(t) != (known == 0) {
                return false;
            }
            let who = Some(s(t, "artistId")).filter(|a| !a.is_empty()).unwrap_or(s(t, "artist"));
            let n = per_artist.entry(who.to_string()).or_default();
            *n += 1;
            *n <= others
        })
        .collect();
    let (mut out, mut used) = (Vec::new(), 0usize);
    while out.len() < RADIO_SONGS {
        let turn = (used as f64) < (out.len() + 1) as f64 * share;
        let from_mine = if turn { !mine.is_empty() } else { rest.is_empty() };
        let Some(t) = (if from_mine { mine.pop_front() } else { rest.pop_front() }) else { break };
        used += usize::from(from_mine);
        out.push(t);
    }
    out
}

fn norm(text: &str) -> String {
    text.nfkd().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn by_artist(items: &[Value], artist: &str, kind: &str) -> Vec<Value> {
    let who = norm(artist);
    items.iter().filter(|x| x["type"] == kind && norm(s(x, "artist")).contains(&who)).cloned().collect()
}

/// Zostaje to, czego nie było w historii z 90 dni, ułożone według ulubionych wykonawców.
async fn fresh(from: Vec<Value>, limit: usize) -> Vec<Value> {
    let cands = from.iter().map(cand).collect();
    let ids = blocking(move || zp::taste_discover(cands, filters::blocked(), limit)).await.unwrap_or_default();
    ids.iter().filter_map(|id| from.iter().find(|t| s(t, "id") == id).cloned()).collect()
}

/// Najczęściej grane utwory i ich radia, po kolei z każdego.
pub async fn offline_mix(limit: usize) -> Vec<Value> {
    let p = blocking(taste).await.unwrap_or_default();
    let ask = |id: &Value| id.as_str().map(|id| zp::rt::spawn(innertube::radio_native(id.into(), true, None)));
    let jobs: Vec<_> = list(&p["seeds"]).iter().filter_map(ask).collect();
    let mut radios = Vec::new();
    for job in jobs {
        radios.push(list(&job.await.ok().and_then(Result::ok).unwrap_or_default()));
    }
    interleave(&radios, limit)
}

/// Półki liczone z historii odsłuchań; działają też bez konta YouTube Music.
pub async fn local_recs() -> Vec<Value> {
    let p = blocking(taste).await.unwrap_or_default();
    if p["plays"].as_i64().unwrap_or(0) < MIN_TASTE_PLAYS {
        return Vec::new();
    }
    let names = |k: &str, n: usize| -> Vec<String> { list(&p[k]).iter().take(n).filter_map(|x| x.as_str().map(str::to_string)).collect() };
    let artists = names("artists", 4);
    let find = |params: &'static str| -> Vec<_> {
        let ask = |a: &String| zp::rt::spawn(innertube::search_filter_native(a.clone(), params.into(), None));
        artists.iter().map(ask).collect()
    };
    let radio = |id: &String| zp::rt::spawn(innertube::radio_native(id.clone(), false, None));
    let radios: Vec<_> = names("seeds", 3).iter().map(radio).collect();
    let (albums, videos) = (find(ALBUMS_PARAMS), find(VIDEOS_PARAMS));
    let mut songs = Vec::new();
    for r in radios {
        songs.push(list(&r.await.ok().and_then(Result::ok).unwrap_or_default()));
    }
    let (mut records, mut clips) = (Vec::new(), Vec::new());
    for (jobs, kind, max, out) in [(albums, "album", 4, &mut records), (videos, "track", usize::MAX, &mut clips)] {
        for (job, artist) in jobs.into_iter().zip(&artists) {
            let page = job.await.ok().and_then(Result::ok).unwrap_or_default();
            let mut hits = by_artist(&list(&page["items"]), artist, kind);
            hits.truncate(max);
            out.push(hits);
        }
    }
    let shelves = [
        ("local-recs-songs", "recsSongs", fresh(interleave(&songs, 150), 24).await),
        ("local-recs-albums", "recsAlbums", interleave(&records, 16)),
        ("local-recs-videos", "recsVideos", fresh(interleave(&clips, 60), 16).await),
    ];
    let full = shelves.into_iter().filter(|x| !x.2.is_empty());
    full.map(|(id, title, items)| json!({ "id": id, "title": tr(title), "items": items })).collect()
}

const COMMUNITY: &[&str] = &[
    "community", "społeczności", "comunidad", "communauté", "comunidade", "других пользователей", "topluluktan", "dari komunitas",
    "mọi người tạo", "उपयोगकर्ताओं की प्लेलिस्ट", "จากชุมชน", "コミュニティ", "커뮤니티", "来自社区", "社群播放清單",
];
// tytuły w 20 językach z odpowiedzi YTM dla zalogowanego konta; ostatnia grupa ma jeszcze WORDS i YOURS
const GROUPS: [&[&str]; 5] = [
    &[
        "mixed for you", "mixes for you", "dla ciebie: składanki", "składanki dla ciebie", "miksy dla ciebie", "supermix",
        "replay", "recap", "podsumowani", "empfohlene mixe", "мікси для вас", "sizin için derlenenler", "맞춤 믹스", "个性化合辑",
        "özetler", "ハイライト", "돌아보기", "الملخّصات",
    ],
    &[
        "albums for you", "albumy dla ciebie", "alben für dich", "álbumes para ti", "album per te", "आपके लिए एल्बम", "อัลบั้มสำหรับคุณ",
        "추천 앨범",
    ],
    &[
        "music videos for you", "recommended music videos", "teledyski dla ciebie", "polecane teledyski", "musikvideos für dich",
        "vídeos musicales para ti", "clips musicaux pour vous", "video musicali per te", "vídeos de música recomendados",
        "muziekvideo's voor jou", "видеоклипы для вас", "музичні відео для вас", "önerilen müzik videoları", "video musik untuk anda",
        "video nhạc cho bạn", "فيديوهات موسيقيّة", "आपके लिए म्यूज़िक वीडियो", "มิวสิกวิดีโอสำหรับคุณ", "おすすめのミュージック ビデオ",
        "추천 뮤직비디오", "推荐的音乐视频", "推薦音樂影片",
    ],
    COMMUNITY,
    &[
        "listen again", "posłuchaj ponownie", "posłuchaj jeszcze raz", "noch mal anhören", "vuelve a escucharlo", "réécouter",
        "ascolta di nuovo", "ouvir novamente", "ouvir de novo", "opnieuw luisteren", "послушать ещё раз", "послухати ще раз",
        "yeniden dinleyin", "dengarkan lagi", "nghe lại", "الاستماع مجددًا", "फिर से सुनें", "ฟังอีกครั้ง", "もう一度聴く", "다시 듣기",
        "再听一遍", "再聽一次", "speed dial", "shorts",
        "forgotten favorites", "forgotten favourites", "zapomniane", "utwory z przeszłości", "vergessene favoriten",
        "favoritos olvidados", "favoris à redécouvrir", "preferiti che non ascolti", "favoritos antigos", "vergeten favorieten",
        "вы давно не слушали", "забуте вибране", "unutulan favoriler", "favorit yang terlupakan", "nhạc yêu thích dần trôi",
        "لم تستمع إليه مؤخرًا", "भूले-बिसरे", "รายการโปรดที่ถูกลืม", "最近聞いていないお気に入り", "잊고 있던", "老歌重温", "重溫舊愛",
        "similar to", "podobne do", "similares a", "en rapport avec", "parecido com", "vergelijkbaar met", "похоже на", "схожі на",
        "şuna benzer", "mirip dengan", "tương tự như", "मिलता-जुलता", "คล้ายกับ", "似ているかも", "유사한 음악", "类似于", "風格近似",
        "more from", "for you", "dla ciebie", "für dich", "pour vous", "para você", "voor jou", "для вас", "untuk anda", "cho bạn",
        "sizin için", "आपके लिए", "สำหรับคุณ", "تناسب ذوقك",
    ],
];
// same całe słowa (\b), bo „para ti” jest też w środku innych zwrotów
const WORDS: [&str; 3] = ["simile a", "para ti", "per te"];
const YOURS: &str = "your|twoje|twój|twoja|dein|deine|tu|tus|vos|votre|i tuoi|le tue|il tuo|la tua|seu|seus|sua|suas";
const ORDER: [&str; 8] = [
    "mixesForYou", "libAlbums", "forYouVideos", "forYouCommunity", "libSongs", "libPlaylists", "libArtists", "podcasts",
];

fn has_words(text: &str, words: &str) -> bool {
    let edge = |c: Option<char>| c.is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
    text.match_indices(words)
        .any(|(i, m)| edge(text[..i].chars().next_back()) && edge(text[i + m.len()..].chars().next()))
}

fn group_of(title: &str) -> Option<usize> {
    let t = title.to_lowercase();
    let yours = || YOURS.split('|').any(|y| t.strip_prefix(y).is_some_and(|r| r.starts_with(' ')));
    GROUPS
        .iter()
        .position(|g| g.iter().any(|k| t.contains(k)))
        .or_else(|| (WORDS.iter().any(|x| has_words(&t, x)) || yours()).then_some(4))
}

fn plain(id: &str) -> &str {
    id.strip_prefix("VL").unwrap_or(id)
}

/// Rodzaj pozycji to od razu klucz tytułu sekcji.
fn kind_of(t: &Value, community: bool) -> &'static str {
    let id = plain(s(t, "id"));
    match s(t, "type") {
        // RDCLAK to playlisty redakcji YTM, reszta RD… to składanki i radia
        "playlist" if id.starts_with("RD") && !id.starts_with("RDCLAK") => "mixesForYou",
        "playlist" if community => "forYouCommunity",
        "playlist" => "libPlaylists",
        "album" => "libAlbums",
        "artist" | "profile" => "libArtists",
        "podcast" => "podcasts",
        // teledysk ma miniaturę z filmu, a utwór okładkę albumu
        _ if s(t, "cover").contains("i.ytimg.com/vi/") => "forYouVideos",
        _ => "libSongs",
    }
}

/// po jednej sekcji na rodzaj z półek zależnych od konta; w sekcji zostaje kolejność z YTM.
fn pick_for_you(sections: &[Value], quick: &[Value]) -> Vec<Value> {
    let items = |x: &Value| list(&x["items"]);
    let mut ranked: Vec<(usize, &Value)> = sections
        .iter()
        .filter(|x| !items(x).is_empty())
        .filter_map(|x| {
            let own = items(x).iter().any(|i| plain(s(i, "id")).starts_with("RDTMAK"));
            // „Podobne do” stoi w nadtytule, a tytułem jest sam wykonawca
            let group = || group_of(s(x, "title")).or_else(|| group_of(s(x, "strapline")));
            Some((if own { 0 } else { group()? }, x))
        })
        .collect();
    ranked.sort_by_key(|r| r.0);
    let mut seen: HashSet<String> = quick.iter().map(|t| s(t, "id").to_string()).collect();
    let mut kinds: HashMap<&str, Vec<Value>> = HashMap::new();
    for (_, section) in ranked {
        let title = s(section, "title").to_lowercase();
        let community = COMMUNITY.iter().any(|k| title.contains(k));
        for t in items(section).into_iter().filter(|t| seen.insert(s(t, "id").to_string())) {
            kinds.entry(kind_of(&t, community)).or_default().push(t);
        }
    }
    let mut out = Vec::new();
    for kind in ORDER {
        if let Some(items) = kinds.remove(kind) {
            out.push(json!({ "title": tr(kind), "items": items }));
        }
        // szybki wybór staje zaraz po składankach
        if kind == "mixesForYou" && !quick.is_empty() {
            out.push(json!({ "title": tr("quickPicks"), "items": quick }));
        }
    }
    out
}

/// Osobiste półki Głównej konta; `on` dostaje stan po każdej stronie. Bez konta pusto.
pub async fn for_you(mut on: impl FnMut(Vec<Value>) + Send) {
    if !innertube::native_signed_in() {
        return;
    }
    let (mut all, mut quick) = (Vec::new(), Vec::new());
    let mut from = (Some("FEmusic_home".to_string()), None, None);
    // limit, żeby jedno wejście w zakładkę nie pobierało całego kanału Głównej
    for _ in 0..9 {
        let Ok(p) = innertube::browse_native(from.0, None, from.1, from.2).await else { break };
        let (sections, picks) = crate::home::split_quick_picks(crate::home::dedupe(list(&p["sections"])));
        if quick.is_empty() {
            quick = picks;
        }
        all = crate::home::dedupe(all.into_iter().chain(sections).collect());
        on(pick_for_you(&all, &quick));
        let Some(next) = p["next"].as_str() else { break };
        from = (None, Some(next.to_string()), p["visitor"].as_str().map(str::to_string));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: &str, kind: &str, artist: &str) -> Value {
        json!({ "id": id, "type": kind, "title": id, "artist": artist, "cover": "" })
    }

    fn ids(l: &[Value]) -> Vec<&str> {
        l.iter().map(|x| s(x, "id")).collect()
    }

    #[test]
    fn for_you_groups_account_shelves_by_kind() {
        let mut video = t("vidAAAAAAAA", "track", "x");
        video["cover"] = json!("https://i.ytimg.com/vi/vidAAAAAAAA/mqdefault.jpg");
        let sections = [
            json!({ "title": "Charts", "items": [t("nope", "track", "x")] }),
            json!({ "title": "From the community", "items": [t("VLPLcommunity", "playlist", "x")] }),
            json!({ "title": "Listen again", "items": [t("song", "track", "x"), t("quick", "track", "x"), video] }),
            json!({ "title": "Anything", "items": [t("VLRDTMAK5uy_x", "playlist", "x")] }),
            json!({ "title": "Twoje daily", "items": [t("VLRDCLAK5uy_x", "playlist", "x"), t("song", "track", "x")] }),
        ];
        let out = pick_for_you(&sections, &[t("quick", "track", "x")]);
        let got: Vec<(&str, Vec<&str>)> = out.iter().map(|x| (s(x, "title"), ids(x["items"].as_array().unwrap()))).collect();
        let want = [
            (tr("mixesForYou"), vec!["VLRDTMAK5uy_x"]),
            (tr("quickPicks"), vec!["quick"]),
            (tr("forYouVideos"), vec!["vidAAAAAAAA"]),
            (tr("forYouCommunity"), vec!["VLPLcommunity"]),
            (tr("libSongs"), vec!["song"]),
            (tr("libPlaylists"), vec!["VLRDCLAK5uy_x"]),
        ];
        assert_eq!(got.len(), want.len());
        for (g, w) in got.iter().zip(&want) {
            assert_eq!((g.0, &g.1), (w.0.as_str(), &w.1));
        }
        assert_eq!(group_of("Música para ti"), Some(4));
        assert_eq!(group_of("Compara tirano"), None);
        assert_eq!(group_of("Yourself"), None);
        assert_eq!(group_of("Posłuchaj jeszcze raz"), Some(4));
        assert_eq!(group_of("ŞUNA BENZER:"), Some(4));
        let similar = json!({ "title": "Any Artist", "strapline": "SCHOŻI", "items": [t("a", "track", "x")] });
        assert!(pick_for_you(std::slice::from_ref(&similar), &[]).is_empty());
        let similar = json!({ "title": "Any Artist", "strapline": "Podobne do", "items": similar["items"] });
        assert_eq!(pick_for_you(&[similar], &[]).len(), 1);
    }

    #[test]
    fn radio_keeps_the_share_of_chosen_artists() {
        let own = [(0..60).map(|i| t(&format!("a{i}"), "track", "A")).collect::<Vec<_>>()];
        let similar = [(0..60).map(|i| t(&format!("s{i}"), "track", &format!("S{}", i / 3))).collect::<Vec<_>>()];
        let count = |l: &[Value]| l.iter().filter(|x| s(x, "artist") == "A").count();
        let most = pick_radio(&own, &similar, 1, 0, |_| false);
        assert_eq!((most.len(), count(&most)), (50, 38));
        // „wielu różnych” bierze po jednym utworze innego wykonawcy, więc reszta miejsc wraca do wybranych
        let varied = pick_radio(&own, &similar, 1, 2, |_| false);
        assert_eq!((varied.len(), count(&varied)), (50, 30));
        // „tylko nowe” nie bierze niczego, co już grało
        assert!(pick_radio(&own, &similar, 2, 1, |_| true).is_empty());
        let id = radio_id(&["UCa".into(), "UCb".into()], 2, 0);
        assert_eq!(id, "mix:radio:20:UCa,UCb");
        assert_eq!(radio_parts(&id[10..]), Some((2, 0, vec!["UCa".into(), "UCb".into()])));
    }

    #[test]
    fn mixes_get_different_covers_and_dates() {
        let track = |id: &str| json!({ "id": id, "title": id, "artist": "x" });
        let mixes = json!({ "part": 2, "day": [track("aaaaaaaaaaa")], "repeat": [track("aaaaaaaaaaa"), track("bbbbbbbbbbb")],
            "forgotten": [], "year": [track("aaaaaaaaaaa")] });
        let shelf = mix_shelf(&mixes, (2026, 12, 22), "en").unwrap();
        let items = shelf["items"].as_array().unwrap();
        assert_eq!(ids(items), ["mix:day", "mix:repeat", "mix:year"]);
        assert!(s(&items[1], "coverLarge").contains("bbbbbbbbbbb"));
        assert_eq!(s(&items[0], "artist"), format!("Tuesday, {}", tr("mixEvening")));
        assert_eq!(s(&items[2], "artist"), "December 2025");
        assert!(mix_shelf(&json!({ "part": 0 }), (2026, 1, 1), "en").is_none());
    }

    #[test]
    fn artist_names_match_without_marks() {
        let items = [t("a", "album", "Björk & Friends"), t("b", "track", "Bjork"), t("c", "album", "Other")];
        assert_eq!(ids(&by_artist(&items, "bjork", "album")), ["a"]);
        assert_eq!(ids(&by_artist(&items, "Björk", "track")), ["b"]);
    }
}
