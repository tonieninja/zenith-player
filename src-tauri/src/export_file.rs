use tauri::{AppHandle, Manager};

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

#[tauri::command(async)]
pub fn save_playlist_export(
    app: AppHandle,
    name: String,
    ext: String,
    contents: String,
) -> Result<String, String> {
    let ext = match ext.as_str() {
        "csv" | "json" | "m3u8" => ext,
        _ => return Err("bad extension".into()),
    };
    save(&app, &name, &ext, contents.as_bytes())
}

/// Nowy plik w Pobranych; zajęta nazwa dostaje numer, nic nie jest nadpisywane.
pub(crate) fn save(
    app: &AppHandle,
    name: &str,
    ext: &str,
    contents: &[u8],
) -> Result<String, String> {
    let dir = app
        .path()
        .download_dir()
        .or_else(|_| app.path().document_dir())
        // i3 albo sway bez xdg-user-dirs nie mają ani Pobranych, ani Dokumentów
        .or_else(|_| app.path().home_dir())
        .map_err(|e| e.to_string())?;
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

#[cfg(test)]
mod tests {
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
