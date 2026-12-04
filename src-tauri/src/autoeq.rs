use serde::Serialize;
use std::sync::Mutex;

use crate::native_audio::{parse_equalizer_apo, PeqBand};

const BASE: &str = "https://raw.githubusercontent.com/jaakkopasanen/AutoEq/master/results";
const UA: &str = "Zenith";

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Hit {
    pub name: String,
    pub source: String,
    pub path: String,
}

#[derive(Serialize)]
pub struct Profile {
    pub preamp: f64,
    pub bands: Vec<PeqBand>,
}

// indeks ma ~9 tys. słuchawek (800 KB); pobieramy go raz na sesję i tylko po wpisaniu nazwy
static INDEX: Mutex<Vec<Hit>> = Mutex::new(Vec::new());

/// Wiersz „- [Nazwa](./źródło/typ/Nazwa) by Źródło on Sprzęt”.
fn parse_index(md: &str) -> Vec<Hit> {
    md.lines()
        .filter_map(|l| {
            let rest = l.strip_prefix("- [")?;
            let (name, rest) = rest.split_once("](./")?;
            // nazwy mają nawiasy, np. „(ANC Off)”, więc ścieżkę kończy dopiero „) by ”
            let (path, source) = rest.split_once(") by ")?;
            let source = source.trim();
            Some(Hit {
                name: name.to_string(),
                source: source.to_string(),
                path: path.to_string(),
            })
        })
        .collect()
}

fn search_in(index: &[Hit], query: &str) -> Vec<Hit> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    index
        .iter()
        .filter(|h| {
            let name = h.name.to_lowercase();
            words.iter().all(|w| name.contains(w))
        })
        .take(30)
        .cloned()
        .collect()
}

async fn get_text(url: &str, max: usize) -> Result<String, String> {
    let http = crate::player::client(UA, 20, true).ok_or("http client")?;
    let res = http.get(url).send().await.map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status().as_u16()));
    }
    let body = res.bytes().await.map_err(|e| e.to_string())?;
    if body.len() > max {
        return Err("response too big".into());
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

#[tauri::command]
pub async fn autoeq_search(query: String) -> Result<Vec<Hit>, String> {
    let empty = INDEX.lock().map(|g| g.is_empty()).unwrap_or(true);
    if empty {
        let list = parse_index(&get_text(&format!("{BASE}/INDEX.md"), 4 << 20).await?);
        if list.is_empty() {
            return Err("empty index".into());
        }
        *INDEX.lock().unwrap_or_else(|e| e.into_inner()) = list;
    }
    let g = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    Ok(search_in(&g, &query.chars().take(100).collect::<String>()))
}

/// Ścieżka musi pochodzić z indeksu, więc okno nie poprosi o dowolny adres.
#[tauri::command]
pub async fn autoeq_fetch(path: String) -> Result<Profile, String> {
    let known = INDEX
        .lock()
        .map(|g| g.iter().any(|h| h.path == path))
        .unwrap_or(false);
    if !known {
        return Err("unknown profile".into());
    }
    let last = path.rsplit('/').next().unwrap_or_default();
    let url = format!("{BASE}/{path}/{last}%20ParametricEQ.txt");
    parse_profile(get_text(&url, 64 << 10).await?)
}

#[tauri::command]
pub fn peq_parse(text: String) -> Result<Profile, String> {
    if text.len() > 64 << 10 {
        return Err("file too big".into());
    }
    parse_profile(text)
}

fn parse_profile(text: String) -> Result<Profile, String> {
    let (preamp, bands) = parse_equalizer_apo(&text)?;
    Ok(Profile { preamp, bands })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_index_lines_and_finds_by_words() {
        let md = "# Index\n\n- [1MORE Aero (ANC Off)](./HypetheSonics/GRAS%20RA0045%20in-ear/1MORE%20Aero%20(ANC%20Off)) by HypetheSonics on GRAS RA0045\n- [Sennheiser HD 600](./oratory1990/over-ear/Sennheiser%20HD%20600) by oratory1990\n";
        let idx = parse_index(md);
        assert_eq!(idx.len(), 2);
        assert_eq!(
            idx[0].path,
            "HypetheSonics/GRAS%20RA0045%20in-ear/1MORE%20Aero%20(ANC%20Off)"
        );
        assert_eq!(idx[1].source, "oratory1990");
        assert_eq!(search_in(&idx, "hd 600")[0].name, "Sennheiser HD 600");
        assert!(search_in(&idx, "  ").is_empty());
    }
}
