//! Cyrylica, greka, gruziński i pismo arabskie: zamiana litera po literze, bez słownika.

use unicode_normalization::UnicodeNormalization;

fn cyrillic_letter(c: char) -> Option<&'static str> {
    Some(match c {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' | 'ґ' => "g",
        'д' => "d",
        'ђ' => "đ",
        'е' | 'э' => "e",
        'ё' => "yo",
        'є' => "ye",
        'ж' => "zh",
        'з' => "z",
        'и' | 'і' => "i",
        'ї' => "yi",
        'й' | 'ы' => "y",
        'ј' => "j",
        'к' => "k",
        'л' => "l",
        'љ' => "lj",
        'м' => "m",
        'н' => "n",
        'њ' => "nj",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'ћ' => "ć",
        'у' => "u",
        'ў' => "w",
        'ф' => "f",
        'х' => "kh",
        'ц' => "ts",
        'ч' => "ch",
        'џ' => "dž",
        'ш' => "sh",
        'щ' => "shch",
        'ъ' | 'ь' => "",
        'ю' => "yu",
        'я' => "ya",
        _ => return None,
    })
}

pub fn cyrillic(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        let low = lower(ch);
        match cyrillic_letter(low) {
            None => out.push(ch),
            Some(s) => push_as(&mut out, s, ch != low),
        }
    }
    out
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn push_as(out: &mut String, s: &str, upper: bool) {
    let mut rest = s.chars();
    if upper {
        out.extend(rest.next().into_iter().flat_map(char::to_uppercase));
    }
    out.push_str(rest.as_str());
}

pub fn is_greek(c: char) -> bool {
    matches!(c, '\u{370}'..='\u{3ff}' | '\u{1f00}'..='\u{1fff}')
}

fn greek_letter(c: char) -> Option<&'static str> {
    Some(match c {
        'α' => "a",
        'β' => "v",
        'γ' => "g",
        'δ' => "d",
        'ε' => "e",
        'ζ' => "z",
        'η' | 'ι' => "i",
        'θ' => "th",
        'κ' => "k",
        'λ' => "l",
        'μ' => "m",
        'ν' => "n",
        'ξ' => "x",
        'ο' | 'ω' => "o",
        'π' => "p",
        'ρ' => "r",
        'σ' | 'ς' => "s",
        'τ' => "t",
        'υ' => "y",
        'φ' => "f",
        'χ' => "ch",
        'ψ' => "ps",
        ';' => "?",
        '\u{387}' => ";",
        _ => return None,
    })
}

/// ELOT 743, czyli zapis z greckich paszportów i tablic drogowych; akcenty znikają.
pub fn greek(text: &str) -> String {
    let accent = |c: char| ('\u{300}'..='\u{36f}').contains(&c);
    let inside = |c: char| c.is_alphabetic() || accent(c);
    let all: Vec<char> = text.nfd().collect();
    let mut out = String::with_capacity(text.len());
    let mut prev = ' ';
    for (i, &c) in all.iter().enumerate() {
        let low = lower(c);
        let next = all.get(i + 1).map_or(' ', |c| lower(*c));
        // akcent rozdziela dwuznak: „αύριο” to avrio, „άυλος” to aylos
        let split = next == '\u{308}';
        let after = all[i + 1..]
            .iter()
            .find(|c| !accent(**c))
            .map_or(' ', |c| lower(*c));
        let s = match (prev, low) {
            _ if accent(c) => "",
            ('α' | 'ε' | 'η', 'υ') if !split => match "αεηιοωυβγδζλμνρ".contains(after)
            {
                true => "v",
                false => "f",
            },
            ('ο', 'υ') if !split => "u",
            (_, 'γ') if matches!(next, 'γ' | 'ξ' | 'χ') => "n",
            (p, 'μ') if next == 'π' && !inside(p) => "b",
            ('μ', 'π') if i < 2 || !inside(all[i - 2]) => "",
            _ => match greek_letter(low) {
                Some(s) => s,
                None => {
                    out.push(c);
                    prev = low;
                    continue;
                }
            },
        };
        push_as(&mut out, s, c != low);
        prev = low;
    }
    out
}

pub fn is_georgian(c: char) -> bool {
    ('ა'..='ჰ').contains(&c)
}

pub fn georgian(text: &str) -> String {
    const LETTERS: [&str; 33] = [
        "a", "b", "g", "d", "e", "v", "z", "t", "i", "k", "l", "m", "n", "o", "p", "zh", "r", "s",
        "t", "u", "p", "k", "gh", "q", "sh", "ch", "ts", "dz", "ts", "ch", "kh", "j", "h",
    ];
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match is_georgian(c) {
            true => out += LETTERS[c as usize - 'ა' as usize],
            false => out.push(c),
        }
    }
    out
}

pub fn is_arabic(c: char) -> bool {
    matches!(c, '\u{620}'..='\u{64a}' | '\u{66e}'..='\u{6d3}' | '\u{6fa}'..='\u{6ff}'
        | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
}

fn arabic_letter(c: char) -> Option<&'static str> {
    Some(match c {
        'ء' | 'ؤ' | 'ئ' | 'ع' => "'",
        'ب' => "b",
        'ت' | 'ط' | 'ٹ' => "t",
        'ث' => "th",
        'ج' => "j",
        'ح' | 'ه' | 'ہ' | 'ھ' => "h",
        'خ' => "kh",
        'د' | 'ض' | 'ڈ' => "d",
        'ذ' => "dh",
        'ر' | 'ڑ' => "r",
        'ز' | 'ظ' => "z",
        'س' | 'ص' => "s",
        'ش' => "sh",
        'غ' => "gh",
        'ف' => "f",
        'ق' => "q",
        'ك' | 'ک' => "k",
        'ل' => "l",
        'م' => "m",
        'ن' | 'ں' => "n",
        'پ' => "p",
        'چ' => "ch",
        'ژ' => "zh",
        'گ' => "g",
        'ڤ' => "v",
        _ => return None,
    })
}

const VOWEL_LETTERS: &str = "اآأإٱوىيیےةۃ";
const SUN_LETTERS: &str = "تثدذرزسشصضطظلن";
const FATHATAN: char = '\u{64b}';
const SHADDA: char = '\u{651}';
const SUKUN: char = '\u{652}';

// znaki koraniczne, tatwil i znaczniki kierunku nie mają wymowy, a rozbijałyby słowo
fn is_silent(c: char) -> bool {
    matches!(c, '\u{610}'..='\u{61a}' | '\u{653}'..='\u{65f}' | '\u{6d6}'..='\u{6ed}' | '\u{61c}' | '\u{640}'
        | '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

struct Letter {
    c: char,
    marks: String,
}

fn vowel(marks: &str) -> &'static str {
    let has = |c: char| marks.contains(c);
    if has(FATHATAN) {
        "an"
    } else if has('\u{64c}') {
        "un"
    } else if has('\u{64d}') {
        "in"
    } else if has('\u{64e}') || has('\u{670}') {
        "a"
    } else if has('\u{64f}') {
        "u"
    } else if has('\u{650}') {
        "i"
    } else {
        ""
    }
}

fn arabic_word(mut w: Vec<Letter>) -> String {
    if w.iter().map(|l| l.c).eq("الله".chars()) {
        return "allah".into();
    }
    let mut out = String::new();
    let mut start = 0;
    if w.len() >= 4 && matches!(w[0].c, 'ا' | 'ٱ') && w[1].c == 'ل' {
        // asymilacja al- tylko, gdy szadda na literze słonecznej mówi to wprost (ALA-LC pisze al-)
        match arabic_letter(w[2].c) {
            Some(s) if SUN_LETTERS.contains(w[2].c) && w[2].marks.contains(SHADDA) => {
                out = format!("a{s}-");
                w[2].marks = w[2].marks.replacen(SHADDA, "", 1);
            }
            _ => out.push_str("al-"),
        }
        start = 2;
    }
    let mut last = "";
    for k in start..w.len() {
        let Letter { c, marks } = &w[k];
        let first = k == start;
        let next = w.get(k + 1).map(|l| l.c);
        let prev = k.checked_sub(1).map(|p| &w[p]);
        let v = vowel(marks);
        let twice = marks.contains(SHADDA);
        // długa samogłoska po krótkiej tej samej nie podwaja się: kitab, nie kitaab
        let long = |x: &'static str| if last == x { "" } else { x };
        // و i ي bez znaków to spółgłoska albo długa samogłoska; krótkich samogłosek nie zgadujemy
        let glide = |cons: &str, vow: &str| {
            if twice || !v.is_empty() {
                return format!("{cons}{}{v}", if twice { cons } else { "" });
            }
            if marks.contains(SUKUN) || !last.is_empty() {
                return if last == vow { "" } else { cons }.to_string();
            }
            let before_long = next.is_some_and(|n| "اآىةۃ".contains(n));
            let after_long = prev.is_some_and(|p| "اآٱ".contains(p.c));
            if first || before_long || after_long {
                cons
            } else {
                vow
            }
            .to_string()
        };
        let s = match c {
            'ا' | 'ٱ' => if prev.is_some_and(|p| p.marks.contains(FATHATAN)) {
                ""
            } else if v == "an" {
                "an"
            } else if !first {
                long("a")
            } else if v.is_empty() {
                "a"
            } else {
                v
            }
            .to_string(),
            'آ' => if first { "a" } else { "'a" }.into(),
            'أ' if first => if v.is_empty() { "a" } else { v }.into(),
            'أ' => format!("'{v}"),
            'إ' => if first { "i" } else { "'i" }.into(),
            'ى' => match (v, last) {
                ("an", _) => "an",
                (_, "i") => "",
                _ => long("a"),
            }
            .into(),
            'ة' | 'ۃ' if v.is_empty() => long("a").into(),
            'ة' | 'ۃ' => format!("{}t{v}", long("a")),
            'و' => glide("w", "u"),
            'ي' | 'ی' => glide("y", "i"),
            'ے' => "e".into(),
            c => {
                let s = arabic_letter(*c).unwrap_or_default();
                format!("{s}{}{v}", if twice { s } else { "" })
            }
        };
        out.push_str(&s);
        last = if v.len() == 1 { v } else { "" };
    }
    out
}

/// Uproszczona ALA-LC bez znaków diakrytycznych; bez harakatów wynik jest przybliżony.
pub fn arabic(text: &str) -> String {
    let mut out = String::new();
    let mut word: Vec<Letter> = Vec::new();
    for c in text.nfkc().filter(|c| !is_silent(*c)) {
        if matches!(c, '\u{64b}'..='\u{652}' | '\u{670}') {
            if let Some(l) = word.last_mut() {
                l.marks.push(c);
            }
            continue;
        }
        if arabic_letter(c).is_some() || VOWEL_LETTERS.contains(c) {
            word.push(Letter {
                c,
                marks: String::new(),
            });
            continue;
        }
        out.push_str(&arabic_word(std::mem::take(&mut word)));
        out.push(match c {
            '٠'..='٩' => (b'0' + (c as u32 - '٠' as u32) as u8) as char,
            '۰'..='۹' => (b'0' + (c as u32 - '۰' as u32) as u8) as char,
            '،' | '٬' => ',',
            '؛' => ';',
            '؟' => '?',
            '۔' | '٫' => '.',
            '٪' => '%',
            c => c,
        });
    }
    out + &arabic_word(word)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn ar(pairs: &[(&str, &str)]) {
        for (text, want) in pairs {
            assert_eq!(arabic(text), *want, "{text}");
        }
    }

    #[test]
    fn arabic_letters_are_long_vowels_without_guessing_short_ones() {
        ar(&[
            ("أنا هنا", "ana hna"),
            ("حبيبي", "hbibi"),
            ("بيت جاي", "bit jay"),
            ("على", "'la"),
            ("سؤال؟", "s'al?"),
            ("إن شاء الله", "in sha' allah"),
            ("مرحبا يا صديقي", "mrhba ya sdiqi"),
        ]);
    }

    #[test]
    fn arabic_marks_are_used_when_written() {
        ar(&[
            ("مُحَمَّد", "muhammad"),
            ("كِتَابٌ", "kitabun"),
            ("نُور بَيْت", "nur bayt"),
            ("مَدْرَسَةٌ", "madrasatun"),
            ("سَأَلَ", "sa'ala"),
            ("شكرًا شكراً", "shkran shkran"),
        ]);
    }

    #[test]
    fn arabic_article_assimilates_only_before_a_marked_sun_letter() {
        ar(&[
            ("الْقَمَر", "al-qamar"),
            ("الشَّمْس", "ash-shams"),
            ("الشمس", "al-shms"),
            ("الآن", "al-an"),
            ("الف", "alf"),
        ]);
    }

    #[test]
    fn arabic_ligatures_digits_and_persian_letters() {
        ar(&[
            ("ﻻ ١٢٣ ۴۵۶", "la 123 456"),
            ("پدر چای ژاله گل کیک", "pdr chay zhalh gl kik"),
        ]);
    }

    #[test]
    fn greek_pairs_make_one_sound_unless_an_accent_splits_them() {
        for (text, want) in [
            ("Σ'αγαπώ πολύ", "S'agapo poly"),
            ("Καληνύχτα, ουρανέ μου;", "Kalinychta, ourane mou?"),
            (
                "αύριο ευχαριστώ άυλος αϋπνία",
                "avrio efcharisto aylos aypnia",
            ),
            ("Μπάμπη άγγελος μέλι", "Bampi angelos meli"),
        ] {
            assert_eq!(greek(text), want, "{text}");
        }
        assert_eq!(georgian("მიყვარხარ, თბილისო!"), "miqvarkhar, tbiliso!");
    }

    #[test]
    fn cyrillic_keeps_case_and_drops_soft_signs() {
        assert_eq!(cyrillic("Щастя, Київ"), "Shchastya, Kiyiv");
        assert_eq!(cyrillic("Мальчик"), "Malchik");
    }
}
