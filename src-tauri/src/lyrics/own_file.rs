use std::path::Path;

use super::{parse, LyricsResult};

pub(crate) const FILE: &str = "File";
const MAX_LRC: u64 = 1024 * 1024;

/// Tekst, który użytkownik ma przy swoim pliku (`mine`), albo zapisany w pobranym utworze.
pub(crate) struct Own {
    pub lyrics: LyricsResult,
    pub mine: bool,
}

pub(crate) async fn find(id: String) -> Option<Own> {
    // symphonia panikuje na uszkodzonym pliku; w osobnym zadaniu kończy się to brakiem tekstu
    crate::rt::spawn_blocking(move || {
        if let Some(lyrics) = super::studio::found(&id) {
            return Some(Own { lyrics, mine: true });
        }
        if let Some(lyrics) = crate::local_files::bound(&id).and_then(|p| beside(&p)) {
            return Some(Own { lyrics, mine: true });
        }
        let text = crate::opus_tags::read_lyrics(&crate::downloads::file_for(&id)?)?;
        Some(Own {
            lyrics: result(&text)?,
            mine: false,
        })
    })
    .await
    .ok()?
}

/// `.lrc` o tej samej nazwie co utwór, a bez niego tekst z tagów.
fn beside(song: &Path) -> Option<LyricsResult> {
    let lrc = ["lrc", "LRC"].iter().find_map(|e| {
        let p = song.with_extension(e);
        let small = std::fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() <= MAX_LRC);
        result(&decode(&std::fs::read(p).ok().filter(|_| small)?))
    });
    lrc.or_else(|| result(&crate::opus_tags::read_lyrics(song)?))
}

fn result(text: &str) -> Option<LyricsResult> {
    let lines = parse::parse_lrc(text);
    if !lines.is_empty() {
        return Some(LyricsResult::synced(FILE, lines, None));
    }
    let words = re!(r"(?m)^\s*\[[A-Za-z#]+:[^\]]*\]\s*$").replace_all(text, "");
    let words = words.replace('\r', "").trim().to_string();
    (!words.is_empty()).then(|| LyricsResult::plain(FILE, words, None))
}

// starsze pliki .lrc są w kodowaniu systemu (cp1250, GBK), a Notatnik zapisywał UTF-16
pub(crate) fn decode(raw: &[u8]) -> String {
    let wide = |b: &[u8], read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| read(*c)).collect();
        String::from_utf16_lossy(&units)
    };
    match raw {
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => match std::str::from_utf8(raw) {
            Ok(s) => s.to_string(),
            Err(_) => system_text(raw),
        },
    }
}

#[cfg(windows)]
fn system_text(raw: &[u8]) -> String {
    use windows_sys::Win32::Globalization::{MultiByteToWideChar, CP_ACP};
    let len = raw.len() as i32;
    let mut out = vec![0u16; raw.len()];
    // SAFETY: bufor ma miejsce na tyle jednostek, ile jest bajtów, a strona kodowa nigdy nie daje ich więcej
    let n = unsafe { MultiByteToWideChar(CP_ACP, 0, raw.as_ptr(), len, out.as_mut_ptr(), len) };
    String::from_utf16_lossy(&out[..n.max(0) as usize])
}

#[cfg(not(windows))]
fn system_text(raw: &[u8]) -> String {
    raw.iter().map(|&b| b as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_beside_the_song_wins_over_its_tags_and_keeps_its_timing() {
        let dir = std::env::temp_dir().join(format!("zk-own-lyrics-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("Tester - Song.mp3");
        let wav: Vec<f32> = vec![0.0; 44_100];
        crate::audio_export::mp3_from_pcm(&wav, 44_100, &song).unwrap();
        assert!(beside(&song).is_none());
        let mp3 = std::fs::read(&song).unwrap();
        let tagged = crate::audio_export::with_uslt(&mp3, "Pierwsza linia\nDruga linia");
        std::fs::write(&song, tagged).unwrap();
        let tagged = beside(&song).unwrap();
        assert_eq!(tagged.text.as_deref(), Some("Pierwsza linia\nDruga linia"));
        assert_eq!(tagged.provider, FILE);
        std::fs::write(
            song.with_extension("lrc"),
            "[ti:Song]\r\n[00:01.50]Raz\r\n[00:03.00]Dwa",
        )
        .unwrap();
        let synced = beside(&song).unwrap().synced.unwrap();
        assert_eq!((synced[0].time, synced[0].text.as_str()), (1.5, "Raz"));
        // sam nagłówek bez słów nie zasłania tekstu z tagów
        std::fs::write(song.with_extension("lrc"), "[ti:Song]\n[ar:Tester]\n").unwrap();
        assert!(beside(&song).unwrap().has_text());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reads_the_encodings_lrc_files_come_in() {
        let utf16: Vec<u8> = [0xfeff]
            .into_iter()
            .chain("Zażółć".encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode(&utf16), "Zażółć");
        assert_eq!(decode("\u{feff}Zażółć".as_bytes()), "Zażółć");
        assert_eq!(decode("Zażółć".as_bytes()), "Zażółć");
        // bajt spoza UTF-8 nie gubi reszty wiersza, jaka by nie była strona kodowa
        assert!(decode(b"[00:01.00]a\xf3b").starts_with("[00:01.00]a"));
    }
}
