//! Uszkodzone wejścia dla parserów cudzych danych: żadne nie może wywalić programu ani go zawiesić.

use std::time::{Duration, Instant};

/// Wejście, na którym test padł.
struct Shown<'a, T: std::fmt::Debug>(&'a [T]);

impl<T: std::fmt::Debug> Drop for Shown<'_, T> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("input: {:?}", self.0);
        }
    }
}

/// Stała seria, żeby błąd dało się powtórzyć; ZENITH_FUZZ_SEED daje inną.
/// ZENITH_FUZZ_SECS ciągnie ją przez tyle sekund i pilnuje, żeby jedno wejście nie zajęło więcej niż 30 s.
fn run<T: Clone + std::fmt::Debug>(seeds: &[Vec<T>], bits: &[Vec<T>], mut f: impl FnMut(&[T])) {
    let long = std::env::var("ZENITH_FUZZ_SECS").map(|s| s.parse().unwrap());
    let end = long.map(|s| Instant::now() + Duration::from_secs(s));
    let seed: u64 = std::env::var("ZENITH_FUZZ_SEED").map_or(0, |s| s.parse().unwrap());
    let mut x = 0x9E37_79B9_7F4A_7C15_u64 ^ seed;
    let mut rnd = |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        usize::try_from(x % n.max(1) as u64).unwrap_or(0)
    };
    loop {
        for all in seeds {
            for _ in 0..3000 {
                let mut c = all.clone();
                for _ in 0..=rnd(4) {
                    // nagłówki siedzą na początku, a w dużym pliku trafiałaby w nie jedna zmiana na sto
                    let reach = if rnd(2) == 0 { 200 } else { usize::MAX };
                    let at = rnd(c.len().min(reach) + 1);
                    let to = (at + rnd(12)).min(c.len());
                    let bit = &bits[rnd(bits.len())];
                    match rnd(8) {
                        0 => c.truncate(at),
                        1 => drop(c.drain(at..to)),
                        2 => {
                            let piece = c[at..to].to_vec();
                            let many = std::iter::repeat_n(piece, rnd(64)).flatten();
                            drop(c.splice(at..at, many));
                        }
                        3..=5 => drop(c.splice(at..at, bit.iter().cloned())),
                        _ => {
                            let to = (at + bit.len()).min(c.len());
                            drop(c.splice(at..to, bit.iter().cloned()));
                        }
                    }
                }
                let _shown = Shown(&c);
                let begun = Instant::now();
                f(&c);
                assert!(
                    end.is_err() || begun.elapsed() < Duration::from_secs(30),
                    "too slow"
                );
            }
        }
        if end.as_ref().is_ok_and(|end| Instant::now() < *end) {
            continue;
        }
        return;
    }
}

fn each(seeds: &[&str], mut f: impl FnMut(&str)) {
    const BITS: [&str; 16] = [
        "",
        "\0",
        "ł",
        "🎵",
        "[",
        "]",
        "<",
        ">",
        "&#x",
        "%",
        "%c5",
        "\"",
        "-1",
        "99999999999999999999",
        ":",
        "\r\n",
    ];
    let chars = |s: &&str| s.chars().collect::<Vec<char>>();
    let seeds: Vec<_> = seeds.iter().map(chars).collect();
    let bits: Vec<_> = BITS.iter().map(chars).collect();
    run(&seeds, &bits, |c| f(&c.iter().collect::<String>()));
}

/// To samo dla danych binarnych: skrajne długości i liczniki zamiast znaków.
pub(crate) fn bytes(seeds: &[Vec<u8>], f: impl FnMut(&[u8])) {
    let bits = [
        &[0][..],
        &[1],
        &[0x7f],
        &[0x80],
        &[0xff],
        &[0; 4],
        &[0xff; 4],
        &[0x7f, 0xff, 0xff, 0xff],
        &[0xff, 0xff, 0xff, 0x7f],
        &[0; 8],
        &[0xff; 8],
        &[0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
    ];
    run(seeds, &bits.map(<[u8]>::to_vec), f);
}

#[test]
fn broken_lyrics_never_panic() {
    use crate::lyrics::parse::*;
    let lrc = "[ar:X]\n[offset:-120]\n[00:12.34][01:02.5]Zażółć <00:12.40>gęślą <00:13.00>jaźń\n[00:15]v2: 歌";
    let ttml = r#"<tt><head><ttm:agent xml:id="v1" type="person"/></head><body><div><p begin="1.5s" end="00:03.250" ttm:agent="v1"><span begin="1.5" end="2">Ża</span> <span ttm:role="x-bg"><span begin="2" end="3">(oh)</span></span></p></div></body></tt>"#;
    let vtt = "WEBVTT\n\n1\n00:00:01.000 --> 00:00:02,500 align:start\n<c>raz</c> &amp; dwa\n\n00:03.000 --> 00:04.000\ntrzy";
    let rich = r#"[{"ts":1.2,"te":3.4,"l":[{"c":"ż","o":0},{"c":" ","o":0.1}],"x":"ż "}]"#;
    let subs = r#"[{"text":"a","time":{"total":1.5}}]"#;
    each(&[lrc, ttml, vtt, rich, subs], |t| {
        parse_lrc(t);
        parse_ttml(t);
        parse_vtt(t);
        parse_richsync(t);
        parse_mxm_subtitles(t);
        parse_musixmatch_synced(t);
        ttml_time(Some(t));
        decode_entities(t);
        decode_html_entities(t);
        crate::lyrics::own_file::decode(t.as_bytes());
    });
}

#[test]
fn broken_lists_and_pages_never_panic() {
    let m3u = "#EXTM3U\n#PLAYLIST:Lato\n#EXTINF:215,Ż - Ą\nC:\\muzyka\\ż.flac\nfile:///home/a/%C5%BC.mp3\nhttps://youtu.be/dQw4w9WgXcQ";
    let page = r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"name":"L","trackList":[{"title":"a","subtitle":"b","duration":1000}]}}}}}}</script>"#;
    let apple = r#"<script id="serialized-server-data">{"data":[{"data":{"sections":[{"itemKind":"trackLockup","items":[{"title":"a","artistName":"b","duration":1000}]}]}}]}</script>"#;
    let tidal = r#"window.tidalMediaSessionMetadata={"1":{"title":"a","artist":"b"}}<list-item product-type="track" product-id="1"><time slot="duration">3:12</time></list-item>"#;
    let link = "https://open.spotify.com/intl-pl/playlist/37i9dQZF1DXcBWIGoYBM5M?si=1";
    let base = std::path::Path::new("x");
    each(&[m3u, page, apple, tidal, link], |t| {
        crate::m3u::parse(t, base);
        crate::m3u::percent_decode(t);
        let _ = crate::link_import::parse_spotify(t);
        let _ = crate::link_import::parse_apple(t);
        crate::link_import::parse_tidal_embed(t);
        let _ = crate::link_import::classify(t);
        crate::link_import::other_link(t);
        crate::autoeq::parse_index(t);
        crate::spotify_api::parse_track_list(t);
    });
}

#[test]
fn broken_addresses_and_devices_never_panic() {
    let desc = "<root><URLBase>http://10.0.0.2:80/</URLBase><device><UDN>uuid:1</UDN><friendlyName>TV</friendlyName><serviceList><service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType><controlURL>/c</controlURL></service></serviceList></device></root>";
    let apo = "Preamp: -6.1 dB\nFilter 1: ON PK Fc 105 Hz Gain -2.6 dB Q 0.70";
    let small = [
        desc,
        apo,
        "bytes=0-99",
        "bytes 0-99/1234",
        "s=a%3D&sp=sig&url=https%3A%2F%2Fx",
        "GET /callback?code=a%20b&state=c HTTP/1.1",
        "socks5://ala:kot@10.0.0.1:1080",
        "zenith://play/dQw4w9WgXcQ?t=1m2s",
        "ABCD-EFGH-JKLM@https://ntfy.sh",
        "3:25",
        r#"{"format":"zenith-backup","version":1}"#,
        r#""visitorData":"Cgt%3D""#,
        "/cover/240/https%3A%2F%2Fi.ytimg.com%2Fx",
    ];
    let at = url::Url::parse("http://10.0.0.2:80/d.xml").unwrap();
    each(&small, |t| {
        crate::renderer::dlna::parse_desc(t, &at);
        let _ = crate::native_audio::dsp::parse_equalizer_apo(t);
        crate::downloads::parse_range(Some(t), 1000);
        crate::stream_proxy::parse_range(t);
        crate::stream_proxy::parse_content_range(t);
        crate::player::parse_cipher(t);
        crate::player::parse_visitor_data(t);
        crate::spotify_auth::parse_callback(t);
        crate::proxy::parse(t);
        crate::deeplink::video_id(t);
        crate::deeplink::from_args(&[t]);
        crate::together::parse(t);
        crate::stream::parse_length(t);
        crate::cover_cache::parse_path(t);
        crate::cast::decode(t.as_bytes());
        let _ = crate::backup::parse(t);
    });
}

/// Utwory z dysku i pobrane okładki, czyli cudze pliki w dekoderach z bibliotek.
#[test]
#[ignore = "minutes of decoding; ZENITH_FUZZ_SECS makes it longer"]
fn broken_files_never_panic() {
    let dir = std::env::temp_dir().join(format!("zenith-mangled-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let from = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut files: Vec<_> = std::fs::read_dir(from).unwrap().flatten().collect();
    files.sort_by_key(|f| f.file_name());
    files.retain(|f| f.path().extension().is_some_and(|e| e != "sig"));
    let seeds: Vec<_> = files
        .iter()
        .map(|f| std::fs::read(f.path()).unwrap())
        .collect();
    let paths: Vec<_> = files.iter().map(|f| dir.join(f.file_name())).collect();
    let mut n = 0;
    bytes(&seeds, |b| {
        // `run` bierze ziarna po kolei, po 3000 prób
        let path = &paths[n / 3000 % paths.len()];
        n += 1;
        std::fs::write(path, b).unwrap();
        crate::local_files::read_tags(path, &dir);
        crate::local_files::cover(path);
        crate::local_tags::loudness(path);
        crate::opus_tags::read_lyrics(path);
        crate::downloads::slice_of(path, Some("bytes=100-9000"));
        // tak samo czyta plik silnik: od środka i do końca
        if let Ok(mut d) = crate::native_audio::FileDecoder::open(path) {
            let _ = d.seek(1.0);
            while let Ok(Some(_)) = d.next_packet() {}
        }
    });
    std::fs::remove_dir_all(dir).unwrap();
}
