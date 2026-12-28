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

#[cfg(not(windows))]
pub fn key(text: &str) -> Vec<u8> {
    by_letters(text, own_letters(&zenith_player_lib::innertube::native_lang()))
}

/// Litery, które w danym języku stoją osobno, zaraz po swojej podstawowej; inne akcenty nie zmieniają kolejności.
#[cfg(any(not(windows), test))]
fn own_letters(lang: &str) -> &'static str {
    match lang {
        "pl" => "ąćęłńóśźż",
        "es" => "ñ",
        "tr" => "çğöşü",
        "vi" => "ăâđêôơư",
        "cs" => "čřšž",
        "hu" => "öőüű",
        "ro" => "ăâîșț",
        "sv" | "fi" => "åäö",
        "da" | "nb" => "æøå",
        _ => "",
    }
}

#[cfg(any(not(windows), test))]
fn by_letters(text: &str, own: &str) -> Vec<u8> {
    use unicode_normalization::UnicodeNormalization;
    if own.is_empty() {
        return plain(text);
    }
    // w językach z „å” własne litery stoją za „z”, a nie przy swojej podstawowej
    let last = own.contains('å');
    let mut out = String::new();
    for c in text.nfc() {
        let low = c.to_lowercase().next().unwrap_or(c);
        // ogranicznik większy od każdej litery alfabetu: „az” przed „ą”, a „ź” przed „ż”
        let mark = own.chars().position(|o| o == low).and_then(|i| char::from_u32(0xE000 + i as u32));
        match mark {
            Some(m) if last => out.extend(['z', m]),
            _ => out.extend(c.to_lowercase().chain(mark)),
        }
    }
    plain(&out)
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
    fn own_letters_follow_their_base_letter() {
        let key = |t| by_letters(t, own_letters("pl"));
        let mut all = ["Żaba", "Źródło", "Zorza", "Ącki", "Azor", "Łoś", "Lwów", "Bal", "Éclair", "Echo"];
        all.sort_by_key(|t| key(t));
        assert_eq!(all, ["Azor", "Ącki", "Bal", "Echo", "Éclair", "Lwów", "Łoś", "Zorza", "Źródło", "Żaba"]);
        let mut sv = ["Öst", "Ärlig", "Zebra", "Åska", "Orre", "Apa"];
        sv.sort_by_key(|t| by_letters(t, own_letters("sv")));
        assert_eq!(sv, ["Apa", "Orre", "Zebra", "Åska", "Ärlig", "Öst"]);
    }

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
