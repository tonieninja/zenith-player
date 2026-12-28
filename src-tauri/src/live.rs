//! Radio na żywo: stacje z radio-browser.info i nazwa lecącego utworu z metadanych ICY.
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

// publiczne serwery tego samego katalogu; następny dopiero, gdy poprzedni milczy
const HOSTS: [&str; 3] = ["de1", "de2", "fi1"];
const KEY: &str = "zenith_stations";
// tyle stacji zna adres po ponownym uruchomieniu (ulubione i kolejka trzymają samo id), a półka pokazuje pierwsze
const KEPT: usize = 100;
const SHELF: usize = 12;
const LIMIT: usize = 40;

/// Stacje pokazane w tej sesji; kolejka zna samo id, a adres zna tylko katalog.
static SEEN: Mutex<Option<HashMap<String, Value>>> = Mutex::new(None);

/// Stacja w kolejce: „R” na końcu id, którego YouTube nie daje, jak „L” u pliku z dysku.
pub fn is_id(id: &str) -> bool {
    crate::downloads::valid_id(id) && id.ends_with('R')
}

fn kept() -> Vec<Value> {
    let saved = crate::prefs::value(KEY).and_then(|v| serde_json::from_str(&v).ok());
    saved.unwrap_or_default()
}

fn station(id: &str) -> Option<Value> {
    let seen = SEEN.lock().unwrap_or_else(|p| p.into_inner());
    let found = seen.as_ref().and_then(|m| m.get(id).cloned());
    drop(seen);
    found.or_else(|| kept().into_iter().find(|t| t["id"] == id))
}

/// Katalog dopisuje każdy, więc adres nie może wskazywać tego komputera ani sieci domowej.
fn outside(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else {
        return false;
    };
    let public = match u.host() {
        // 100.64.0.0/10 to sieci operatorów i Tailscale
        Some(url::Host::Ipv4(ip)) => {
            !(ip.is_unspecified() || ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64)
        }
        Some(url::Host::Ipv6(ip)) => !ip.is_unspecified() && ip.to_ipv4_mapped().is_none(),
        Some(url::Host::Domain(_)) => true,
        None => false,
    };
    matches!(u.scheme(), "http" | "https") && public && !crate::in_home_network(&u)
}

/// Przekierowanie ze stacji sprawdzane tak samo jak jej adres.
fn http() -> Option<&'static reqwest::Client> {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    crate::stream_proxy::cached_client(&C, || {
        crate::win_proxy::wait();
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .no_gzip()
            .no_brotli()
            .redirect(reqwest::redirect::Policy::custom(|to| {
                if outside(to.url().as_str()) && to.previous().len() < 10 {
                    to.follow()
                } else {
                    to.stop()
                }
            }))
            .build()
    })
}

/// Pozycja kolejki z wpisu katalogu; HLS i kodeków, których silnik nie gra na żywo, nie pokazujemy.
fn track(s: &Value) -> Option<Value> {
    let get = |k: &str| s[k].as_str().unwrap_or("").trim();
    let (url, name) = (get("url_resolved"), get("name"));
    let plays = matches!(get("codec"), "MP3" | "AAC" | "AAC+") && s["hls"] != 1;
    if !plays || name.is_empty() || !outside(url) {
        return None;
    }
    let rate = s["bitrate"].as_u64().filter(|b| *b > 0);
    let about = [
        get("country").to_string(),
        rate.map_or_else(
            || get("codec").into(),
            |b| format!("{} {b} kb/s", get("codec")),
        ),
    ];
    let about: Vec<String> = about.into_iter().filter(|x| !x.is_empty()).collect();
    Some(json!({
        "id": crate::local_files::hash_id(get("stationuuid"), 'R'),
        "type": "track", "title": name, "artist": about.join(" • "), "cover": "", "url": url,
    }))
}

async fn search(filter: &[(&str, &str)]) -> Result<Vec<Value>, String> {
    let ua = concat!("Zenith/", env!("CARGO_PKG_VERSION"));
    let http = crate::player::client(ua, 10, true).ok_or("http client")?;
    let limit = LIMIT.to_string();
    let mut last = String::new();
    for host in HOSTS {
        let r = http
            .get(format!(
                "https://{host}.api.radio-browser.info/json/stations/search"
            ))
            .query(&[
                ("order", "clickcount"),
                ("reverse", "true"),
                ("hidebroken", "true"),
                ("limit", &limit),
            ])
            .query(filter)
            .send()
            .await
            .and_then(|r| r.error_for_status());
        let got = match r {
            Ok(r) => crate::rules::body(r, 4 << 20)
                .await
                .and_then(|b| serde_json::from_slice::<Vec<Value>>(&b).map_err(|e| e.to_string())),
            Err(e) => Err(e.without_url().to_string()),
        };
        match got {
            Ok(list) => {
                let list: Vec<Value> = list.iter().filter_map(track).collect();
                note(&list);
                return Ok(list);
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn note(list: &[Value]) {
    let queued: std::collections::HashSet<String> =
        crate::native_audio::headless::with_queue(|q, _| {
            let id = |t: &Value| t["id"].as_str().map(String::from);
            q.iter().filter_map(id).collect()
        });
    let mut seen = SEEN.lock().unwrap_or_else(|p| p.into_inner());
    let m = seen.get_or_insert_with(HashMap::new);
    // długa sesja szukania nie musi trzymać wszystkich, grane są i tak zapisane
    if m.len() > 1000 {
        m.retain(|id, _| queued.contains(id));
    }
    let id = |t: &Value| t["id"].as_str().unwrap_or("").to_string();
    m.extend(list.iter().map(|t| (id(t), t.clone())));
}

/// Stacja bywa w katalogu w kilku jakościach: na półce zostaje najpopularniejsza, szukanie pokazuje wszystkie.
fn distinct(list: Vec<Value>) -> Vec<Value> {
    let mut names = std::collections::HashSet::new();
    let name = |t: &Value| t["title"].as_str().unwrap_or("").to_lowercase();
    list.into_iter().filter(|t| names.insert(name(t))).collect()
}

/// Półki strony: wyniki szukania albo ostatnio grane, z kraju słuchacza i ze świata. `titles` w tej kolejności.
pub async fn page(query: String, titles: [String; 3]) -> Result<Value, String> {
    let shelf = |title: &str, items: Vec<Value>| json!({ "title": title, "layout": "list", "items": items });
    let [recent, near, world] = titles;
    if !query.is_empty() {
        let list = search(&[("name", &query)]).await?;
        let found = if list.is_empty() {
            Vec::new()
        } else {
            vec![shelf(&query, list)]
        };
        return Ok(found.into());
    }
    let here = [("countrycode", crate::region::content("US"))];
    let (a, b) = tokio::join!(search(&here), search(&[]));
    let kept: Vec<Value> = kept().into_iter().take(SHELF).collect();
    if a.is_err() && kept.is_empty() {
        b.as_ref().map_err(String::clone)?;
    }
    let all = [
        (recent, kept),
        (near, distinct(a.unwrap_or_default())),
        (world, distinct(b.unwrap_or_default())),
    ];
    let full = all.into_iter().filter(|s| !s.1.is_empty());
    Ok(full.map(|(t, list)| shelf(&t, list)).collect())
}

const WATCH: &str = "https://www.youtube.com/watch?v=";

/// Transmisja z YouTube gra jak stacja: bez długości, przewijania i zapisu odsłuchu.
pub fn adopt(video_id: &str, data: &Value) {
    let s = |k: &str| data["videoDetails"][k].as_str().unwrap_or("");
    note(&[json!({
        "id": of(video_id), "type": "track", "title": s("title"), "artist": s("author"),
        "cover": format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"), "url": format!("{WATCH}{video_id}"),
    })]);
}

fn of(video_id: &str) -> String {
    crate::local_files::hash_id(video_id, 'R')
}

/// Stacja, którą gra transmisja o tym id filmu; `None`, gdy to zwykły film.
pub fn of_video(video_id: &str) -> Option<Value> {
    station(&of(video_id))
}

/// Id filmu, gdy stacja jest transmisją z YouTube.
pub fn video(id: &str) -> Option<String> {
    let t = station(id)?;
    t["url"].as_str()?.strip_prefix(WATCH).map(str::to_string)
}

/// Adres stacji dla silnika: przez lokalne proxy, które wyjmuje metadane spomiędzy dźwięku.
pub async fn stream_url(id: &str) -> Option<String> {
    station(id)?;
    crate::stream_proxy::ensure_ready().await.ok()?;
    crate::stream_proxy::live_url(id)
}

/// Publiczny adres i typ stacji dla telewizora, który naszego proxy nie widzi.
pub fn address(id: &str) -> Option<(String, &'static str)> {
    for_tv(&station(id)?)
}

fn for_tv(t: &Value) -> Option<(String, &'static str)> {
    let url = t["url"]
        .as_str()
        .filter(|u| outside(u) && !u.starts_with(WATCH))?;
    let about = t["artist"].as_str().unwrap_or("");
    let mp3 = about.rsplit(" • ").next()?.starts_with("MP3");
    Some((url.into(), if mp3 { "audio/mpeg" } else { "audio/aac" }))
}

/// Strumień stacji i odstęp między metadanymi, gdy serwer je wysyła.
pub async fn open(id: &str) -> Result<(reqwest::Response, Option<Strip>), String> {
    let t = station(id).ok_or("unknown station")?;
    let url = t["url"].as_str().filter(|u| outside(u)).ok_or("bad url")?;
    let r = http()
        .ok_or("http client")?
        .get(url)
        .header("Icy-MetaData", "1")
        .header(
            reqwest::header::USER_AGENT,
            concat!("Zenith/", env!("CARGO_PKG_VERSION")),
        )
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.without_url().to_string())?;
    if !r.status().is_success() {
        return Err(format!("http {}", r.status()));
    }
    let every = r.headers().get("icy-metaint");
    let every = every
        .and_then(|v| v.to_str().ok()?.parse::<usize>().ok())
        .filter(|n| *n > 0);
    Ok((r, every.map(Strip::new)))
}

/// Stacja gra, więc trafia do ostatnio słuchanych; samo połączenie nie znaczy, że dekoder zna jej dźwięk.
pub fn played(id: &str) {
    if !is_id(id) || crate::native_audio::is_private() {
        return;
    }
    if let Some(all) = station(id).and_then(|t| moved_up(kept(), t)) {
        crate::prefs::put_later(KEY, Value::from(all).to_string());
    }
}

/// Lista ze stacją na początku; `None`, gdy już tam stoi.
fn moved_up(mut all: Vec<Value>, t: Value) -> Option<Vec<Value>> {
    if all.first().is_some_and(|x| x["id"] == t["id"]) {
        return None;
    }
    all.retain(|x| x["id"] != t["id"]);
    all.insert(0, t);
    all.truncate(KEPT);
    Some(all)
}

/// Co `every` bajtów dźwięku stoi bajt długości i blok tekstu; dekoder wziąłby go za uszkodzoną ramkę.
pub struct Strip {
    every: usize,
    left: usize,
    // blok w trakcie: ile bajtów ma i to, co już przyszło
    block: Option<(usize, Vec<u8>)>,
}

impl Strip {
    fn new(every: usize) -> Self {
        Strip {
            every,
            left: every,
            block: None,
        }
    }

    /// Sam dźwięk z kawałka strumienia i nazwa utworu, jeśli właśnie doszła.
    pub fn feed(&mut self, mut data: &[u8]) -> (Vec<u8>, Option<String>) {
        let (mut out, mut title) = (Vec::with_capacity(data.len()), None);
        while !data.is_empty() {
            if let Some((len, got)) = &mut self.block {
                let n = (*len - got.len()).min(data.len());
                got.extend_from_slice(&data[..n]);
                data = &data[n..];
                if got.len() == *len {
                    title = title_of(got).or(title);
                    self.block = None;
                    self.left = self.every;
                }
            } else if self.left > 0 {
                let n = self.left.min(data.len());
                out.extend_from_slice(&data[..n]);
                self.left -= n;
                data = &data[n..];
            } else {
                match usize::from(data[0]) * 16 {
                    0 => self.left = self.every,
                    n => self.block = Some((n, Vec::with_capacity(n))),
                }
                data = &data[1..];
            }
        }
        (out, title)
    }
}

/// `StreamTitle='…';`, w nazwie bywa apostrof, a starsze serwery piszą w Latin-1.
fn title_of(block: &[u8]) -> Option<String> {
    let text = match std::str::from_utf8(block) {
        Ok(t) => t.to_string(),
        Err(_) => block.iter().map(|b| char::from(*b)).collect(),
    };
    let rest = text.split_once("StreamTitle='")?.1;
    let title = rest.split_once("';").map_or(rest, |x| x.0);
    let title = title.trim_matches(|c: char| c.is_whitespace() || matches!(c, '\0' | '\'' | '-'));
    (!title.is_empty()).then(|| title.chars().take(200).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_leave_the_sound_wherever_the_stream_is_cut() {
        let mut meta = b"StreamTitle='Don't Stop - Band';StreamUrl='';".to_vec();
        meta.resize(meta.len().div_ceil(16) * 16, 0);
        let mut wire = vec![1u8; 10];
        wire.push((meta.len() / 16) as u8);
        wire.extend(&meta);
        wire.extend([2; 10]);
        wire.push(0);
        wire.extend([3; 4]);
        let want: Vec<u8> = [vec![1; 10], vec![2; 10], vec![3; 4]].concat();
        for cut in [1, 3, 7, 64, 500] {
            let mut s = Strip::new(10);
            let (mut out, mut title) = (Vec::new(), None);
            for part in wire.chunks(cut) {
                let (a, t) = s.feed(part);
                out.extend(a);
                title = t.or(title);
            }
            assert_eq!(out, want, "{cut}");
            assert_eq!(title.as_deref(), Some("Don't Stop - Band"), "{cut}");
        }
        assert_eq!(title_of(b"StreamTitle='Caf\xe9';").as_deref(), Some("Café"));
        assert_eq!(title_of(b"StreamTitle=' - ';\0\0"), None);
    }

    #[test]
    fn a_youtube_broadcast_becomes_a_station_under_its_own_id() {
        assert_eq!(of_video("4t4AQ15yj1M"), None);
        let data = json!({ "videoDetails": { "title": "lofi", "author": "Girl", "isLive": true } });
        adopt("4t4AQ15yj1M", &data);
        let t = of_video("4t4AQ15yj1M").unwrap();
        let id = t["id"].as_str().unwrap();
        assert!(is_id(id));
        assert_eq!(
            (video(id).as_deref(), &t["title"]),
            (Some("4t4AQ15yj1M"), &json!("lofi"))
        );
    }

    #[test]
    fn a_played_station_moves_to_the_top_once() {
        let t = |id: &str| json!({ "id": id });
        let all = moved_up(vec![t("a"), t("b")], t("b")).unwrap();
        assert_eq!(all, [t("b"), t("a")]);
        assert_eq!(moved_up(all, t("b")), None);
        let full = (0..KEPT).map(|n| t(&n.to_string())).collect();
        assert_eq!(moved_up(full, t("b")).unwrap().len(), KEPT);
    }

    #[test]
    fn a_tv_gets_the_public_address_of_a_station_and_its_format() {
        let of = |url: &str, about: &str| for_tv(&json!({ "url": url, "artist": about }));
        let at = "https://radio.example/live";
        assert_eq!(
            of(at, "Poland • MP3 128 kb/s"),
            Some((at.into(), "audio/mpeg"))
        );
        assert_eq!(of(at, "AAC+"), Some((at.into(), "audio/aac")));
        assert_eq!(of("http://192.168.1.1/x", "MP3"), None);
        assert_eq!(of(&format!("{WATCH}4t4AQ15yj1M"), "MP3"), None);
    }

    #[test]
    fn only_stations_the_engine_can_play_from_the_open_internet_are_listed() {
        let s = |url: &str, codec: &str, hls: u8| {
            json!({ "stationuuid": "u-1", "name": " Radio ", "url_resolved": url, "codec": codec,
                "bitrate": 128, "hls": hls, "country": "Poland" })
        };
        let t = track(&s("http://a.example.com/x", "MP3", 0)).unwrap();
        assert_eq!(
            (t["title"].as_str(), t["artist"].as_str()),
            (Some("Radio"), Some("Poland • MP3 128 kb/s"))
        );
        let id = t["id"].as_str().unwrap();
        assert!(
            is_id(id)
                && crate::local_files::is_local_id(id)
                && !crate::media_server::is_server_id(id)
        );
        for (url, codec, hls) in [
            ("http://a.example.com/x", "OGG", 0),
            ("http://a.example.com/x.m3u8", "AAC", 1),
            ("http://127.0.0.1:80/", "MP3", 0),
            ("http://192.168.0.1/", "MP3", 0),
            ("http://[::1]/", "MP3", 0),
            ("http://router/", "MP3", 0),
            ("http://nas.lan/", "MP3", 0),
            ("http://100.100.0.1/", "MP3", 0),
            ("http://[fe80::1]/", "MP3", 0),
            ("http://[::ffff:192.168.0.1]/", "MP3", 0),
            ("file:///c:/x", "MP3", 0),
        ] {
            assert!(track(&s(url, codec, hls)).is_none(), "{url} {codec}");
        }
    }

    #[tokio::test]
    async fn a_station_cannot_redirect_into_the_home_network() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}/", l.local_addr().unwrap());
        let to = format!("HTTP/1.1 302 Found\r\nLocation: {at}router\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let mut b = [0u8; 1024];
                let n = s.read(&mut b).await.unwrap_or(0);
                let inner = b[..n].starts_with(b"GET /router");
                let ok = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = s.write_all(if inner { ok } else { &to }.as_bytes()).await;
            }
        });
        let r = http().unwrap().get(&at).send().await.unwrap();
        assert_eq!(r.status(), 302);
    }

    // sieć: cargo test -- --ignored live_stations
    #[tokio::test]
    #[ignore]
    async fn live_stations_answer() {
        let titles = ["a", "b", "c"].map(String::from);
        let v = page("jazz".into(), titles).await.unwrap();
        assert!(v[0]["items"].as_array().unwrap().len() > 5, "{v}");
    }
}
