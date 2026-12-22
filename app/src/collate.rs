// Kolejność nazw jak Intl.Collator języka aplikacji: „ą” zaraz po „a”, a „Track 9” przed „Track 10”.

/// Klucz do porównywania bajt po bajcie; liczy się raz na nazwę, a nie przy każdym porównaniu.
#[cfg(windows)]
pub fn key(text: &str) -> Vec<u8> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::Globalization::{LCMapStringEx, LCMAP_SORTKEY, NORM_IGNORECASE, SORT_DIGITSASNUMBERS};
    let lang = HSTRING::from(zenith_player_lib::innertube::native_lang());
    let src: Vec<u16> = text.encode_utf16().collect();
    let flags = LCMAP_SORTKEY | NORM_IGNORECASE.0 | SORT_DIGITSASNUMBERS.0;
    let map = |out: Option<&mut [u16]>| {
        // SAFETY: napisy z długością; przy LCMAP_SORTKEY rozmiar celu liczy się w bajtach, więc bufor u16
        // o tylu elementach, ile potrzeba bajtów, jest dwa razy za duży, a nie za mały
        unsafe { LCMapStringEx(&lang, flags, &src, out, None, None, LPARAM(0)) }
    };
    let n = if src.is_empty() { 0 } else { map(None).max(0) as usize };
    let mut buf = vec![0u16; n];
    if n == 0 || map(Some(&mut buf)) <= 0 {
        return plain(text);
    }
    buf.iter().flat_map(|u| u.to_le_bytes()).take(n).collect()
}

// shortcut: poza Windows bez reguł języka („ą” stoi przy „a”); strxfrm z libc, gdy ktoś to zgłosi
#[cfg(not(windows))]
pub fn key(text: &str) -> Vec<u8> {
    plain(text)
}

/// Bez wielkości liter i znaków diakrytycznych; przed liczbą stoi jej długość, więc 9 wypada przed 10.
fn plain(text: &str) -> Vec<u8> {
    let text = crate::library::fold(text);
    let mut out = Vec::with_capacity(text.len() + 4);
    let mut rest = text.as_str();
    while let Some(c) = rest.chars().next() {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let n = rest[..digits].trim_start_matches('0');
        out.extend([b'0', n.len().min(255) as u8]);
        out.extend_from_slice(n.as_bytes());
        rest = &rest[digits..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_letters_go_in_reading_order() {
        for key in [key, plain] {
            assert!(key("Track 9") < key("track 10"));
            assert!(key("007") < key("8"));
            assert!(key("Abba") < key("abc"));
            assert_eq!(key("ABBA"), key("abba"));
            assert!(key("") < key("a"));
        }
        assert!(plain("a1") < plain("ab"), "cyfry przed literami");
    }
}
