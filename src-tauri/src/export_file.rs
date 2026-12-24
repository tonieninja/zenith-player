pub fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_.()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let single = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = single.trim_matches('.').to_string();
    if trimmed.is_empty() {
        return "playlist".into();
    }
    // system plików liczy 255 bajtów, nie znaków; 80 znaków japońskich to ~240 B jeszcze przed „ [id].webm”
    let mut out = String::new();
    for c in trimmed.chars().take(80) {
        if out.len() + c.len_utf8() > 200 {
            break;
        }
        out.push(c);
    }
    out.trim_end_matches([' ', '.']).to_string()
}

pub(crate) fn downloads() -> Result<std::path::PathBuf, String> {
    ::dirs::download_dir()
        .or_else(::dirs::document_dir)
        // i3 albo sway bez xdg-user-dirs nie mają ani Pobranych, ani Dokumentów
        .or_else(::dirs::home_dir)
        .ok_or_else(|| "no downloads folder".to_string())
}

/// Nowy plik w Pobranych; zajęta nazwa dostaje numer, nic nie jest nadpisywane.
pub(crate) fn save(name: &str, ext: &str, contents: &[u8]) -> Result<String, String> {
    let dir = downloads()?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let base = safe_name(name);
    let mut path = dir.join(format!("{base}.{ext}"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{base} ({n}).{ext}"));
        n += 1;
    }
    std::fs::write(&path, contents).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

fn csv_cell(raw: &str) -> String {
    // Excel i Calc liczą komórkę od =, +, -, @ albo tabulatora jako formułę, a tytuł pisze ktokolwiek
    let s = if raw.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{raw}")
    } else {
        raw.to_string()
    };
    if s.contains(['"', ',', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

fn text(e: &serde_json::Value, k: &str) -> String {
    e[k].as_str().unwrap_or_default().to_string()
}

/// Nagłówek z nazwą listy i jeden wiersz na utwór.
pub fn playlist_csv(title: &str, entries: &[serde_json::Value]) -> String {
    let mut out = format!("# {}\n", title.replace(['\r', '\n'], " "));
    out.push_str("title,artist,album,duration_sec,youtube_url\n");
    for e in entries {
        let dur = e["durationSec"]
            .as_f64()
            .map(|d| d.to_string())
            .unwrap_or_default();
        let url = format!("https://music.youtube.com/watch?v={}", text(e, "videoId"));
        let row = [
            text(e, "title"),
            text(e, "artist"),
            text(e, "album"),
            dur,
            url,
        ];
        out.push_str(
            &row.iter()
                .map(|c| csv_cell(c))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push('\n');
    }
    out
}

/// Czas jak Date.toISOString.
pub fn playlist_json(title: &str, entries: &[serde_json::Value]) -> String {
    let t = time::OffsetDateTime::now_utc();
    let at = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.year(),
        t.month() as u8,
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.millisecond()
    );
    let tracks: Vec<serde_json::Value> = entries
        .iter()
        .map(|e| {
            serde_json::json!({
                "title": text(e, "title"),
                "artist": text(e, "artist"),
                "album": text(e, "album"),
                "durationSec": e["durationSec"],
                "videoId": text(e, "videoId"),
            })
        })
        .collect();
    let doc = serde_json::json!({ "title": title, "exportedAt": at, "tracks": tracks });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

/// Rozszerzenie i treść pliku z wpisów playlisty (`videoId`, `title`, `artist`, `album`, `durationSec`).
fn playlist_text(
    ext: &str,
    name: &str,
    entries: &[serde_json::Value],
) -> Result<(&'static str, String), String> {
    match ext {
        "csv" => Ok(("csv", playlist_csv(name, entries))),
        "json" => Ok(("json", playlist_json(name, entries))),
        "m3u" => {
            let tracks: Vec<crate::library::TrackIn> = entries
                .iter()
                .map(|e| crate::library::TrackIn {
                    id: text(e, "videoId"),
                    title: text(e, "title"),
                    artist: text(e, "artist"),
                    album: Some(text(e, "album")).filter(|a| !a.is_empty()),
                    duration_sec: e["durationSec"].as_f64(),
                    cover: None,
                    explicit: None,
                })
                .collect();
            Ok(("m3u8", crate::m3u::write(name, &tracks)))
        }
        _ => Err("bad extension".into()),
    }
}

/// Plik w miejscu wybranym przez użytkownika; None, gdy zamknął okno.
/// Czeka na użytkownika, więc woła się poza wątkiem okna.
pub fn playlist_file(
    ext: &str,
    name: &str,
    entries: &[serde_json::Value],
) -> Result<Option<String>, String> {
    let (ext, text) = playlist_text(ext, name, entries)?;
    ask(ext, name, text.as_bytes())
}

/// Tekst w miejscu wybranym przez użytkownika; None, gdy zamknął okno. Czeka, więc poza wątkiem okna.
pub fn save_text_as(ext: &str, name: &str, text: &str) -> Result<Option<String>, String> {
    ask(ext, name, text.as_bytes())
}

/// PNG w miejscu wybranym przez użytkownika; None, gdy zamknął okno. Woła się poza wątkiem okna.
pub fn image_file(name: &str, png: &[u8]) -> Result<Option<String>, String> {
    ask("png", name, png)
}

fn ask(ext: &str, name: &str, body: &[u8]) -> Result<Option<String>, String> {
    let mut dialog = rfd::FileDialog::new()
        .add_filter(ext.to_uppercase(), &[ext])
        .set_file_name(format!("{}.{ext}", safe_name(name)));
    if let Ok(dir) = downloads() {
        dialog = dialog.set_directory(dir);
    }
    let Some(path) = dialog.save_file() else {
        return Ok(None);
    };
    std::fs::write(&path, body).map_err(|e| e.to_string())?;
    Ok(Some(path.display().to_string()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn playlist_csv_escapes_formulas_and_quotes() {
        let rows = [
            serde_json::json!({ "videoId": "a1", "title": "=SUM(A1)", "artist": "Say \"hi\", ok",
            "album": "", "durationSec": 61 }),
        ];
        let csv = super::playlist_csv("Mix\nnight", &rows);
        assert_eq!(
            csv,
            "# Mix night\ntitle,artist,album,duration_sec,youtube_url\n'=SUM(A1),\"Say \"\"hi\"\", ok\",,61,\
             https://music.youtube.com/watch?v=a1\n"
        );
        let json: serde_json::Value =
            serde_json::from_str(&super::playlist_json("Mix", &rows)).unwrap();
        assert_eq!(json["tracks"][0]["durationSec"], 61);
        assert!(json["exportedAt"].as_str().unwrap().ends_with('Z'));
        let (ext, m3u) = super::playlist_text("m3u", "Mix", &rows).unwrap();
        assert!(ext == "m3u8" && m3u.contains("#EXTINF:61,Say \"hi\", ok - =SUM(A1)\n"));
        assert!(super::playlist_text("exe", "Mix", &rows).is_err());
    }

    #[test]
    fn names_are_safe() {
        assert_eq!(super::safe_name("Gym / Run: 2026?"), "Gym _ Run_ 2026_");
        assert_eq!(super::safe_name("Live   in  Rio "), "Live in Rio");
        assert_eq!(super::safe_name("..."), "playlist");
        assert_eq!(super::safe_name("Muzyka łódź"), "Muzyka łódź");
        let jp = super::safe_name(&"あ".repeat(80));
        assert!(
            jp.len() <= 200 && jp.chars().all(|c| c == 'あ'),
            "{}",
            jp.len()
        );
        assert_eq!(super::safe_name(&"a".repeat(120)).len(), 80);
    }
}
