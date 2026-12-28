//! Pisma Indii łacinką, jakiej ludzie używają w sieci: „tum hi ho”, bez znaków diakrytycznych.
//! Unicode ułożył te pisma równolegle, więc jedna tabela obsługuje wszystkie dziewięć.

use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Script {
    Hindi,
    Bengali,
    Punjabi,
    Gujarati,
    Odia,
    Tamil,
    Telugu,
    Kannada,
    Malayalam,
}
use Script::*;

const SCRIPTS: [Script; 9] = [
    Hindi, Bengali, Punjabi, Gujarati, Odia, Tamil, Telugu, Kannada, Malayalam,
];

/// Pismo i miejsce znaku w jego tabeli.
fn place(c: char) -> Option<(Script, u8)> {
    let n = (c as u32).checked_sub(0x900)?;
    Some((*SCRIPTS.get(n as usize / 0x80)?, (n % 0x80) as u8))
}

pub fn is_indic(c: char) -> bool {
    place(c).is_some()
}

fn vowel(o: u8) -> Option<&'static str> {
    Some(match o {
        0x05 => "a",
        0x06 => "aa",
        0x07 | 0x08 => "i",
        0x09 | 0x0a => "u",
        0x0b | 0x0c => "ri",
        0x0d..=0x0f => "e",
        0x10 => "ai",
        0x11..=0x13 => "o",
        0x14 => "au",
        _ => return None,
    })
}

fn consonant(s: Script, o: u8) -> Option<&'static str> {
    let south = s >= Tamil;
    Some(match o {
        0x15 => "k",
        0x16 | 0x59 => "kh",
        0x17 | 0x5a => "g",
        0x18 => "gh",
        0x19 => "n",
        0x1a if s == Tamil => "s",
        0x1a => "ch",
        0x1b => "chh",
        0x1c => "j",
        0x1d => "jh",
        0x1e => "ny",
        0x1f => "t",
        0x20 => "th",
        0x21 => "d",
        0x22 => "dh",
        0x24 if south => "th",
        0x24 => "t",
        0x25 => "th",
        0x26 => "d",
        0x27 => "dh",
        0x23 | 0x28 | 0x29 => "n",
        0x2a => "p",
        0x2b => "ph",
        0x2c => "b",
        0x2d => "bh",
        0x2e => "m",
        0x2f if s == Bengali => "j",
        0x2f | 0x5f => "y",
        0x30 | 0x31 => "r",
        0x32 | 0x33 => "l",
        0x34 => "zh",
        0x35 => "v",
        0x36 | 0x37 => "sh",
        0x38 => "s",
        0x39 => "h",
        0x58 => "q",
        0x5b => "z",
        // „ladki”, „padhna” po hindi, „bari” po bengalsku
        0x5c if s == Hindi => "d",
        0x5c => "r",
        0x5d if s == Hindi => "dh",
        0x5d => "rh",
        0x5e => "f",
        0x70 if s == Bengali => "r",
        0x71 if s == Bengali => "v",
        _ => return None,
    })
}

/// Kropka pod literą robi z niej inną głoskę.
fn dotted(o: u8) -> u8 {
    match o {
        0x15 => 0x58,
        0x16 => 0x59,
        0x17 => 0x5a,
        0x1c => 0x5b,
        0x21 => 0x5c,
        0x22 => 0x5d,
        0x2b => 0x5e,
        0x2f => 0x5f,
        0x38 => 0x36,
        o => o,
    }
}

/// Spółgłoska z samogłoską; `None` to samogłoska wpisana w literę, którą wymowa czasem gubi.
struct Unit {
    at: u8,
    cons: String,
    vowel: Option<&'static str>,
}

impl Unit {
    fn mute(cons: &str) -> Unit {
        Unit {
            at: 0,
            cons: cons.into(),
            vowel: Some(""),
        }
    }

    fn sounds(&self) -> bool {
        self.vowel != Some("")
    }
}

fn units(s: Script, word: &[u8]) -> Vec<Unit> {
    let mut out: Vec<Unit> = Vec::new();
    let mut twice = false;
    for (i, &o) in word.iter().enumerate() {
        let next = word.get(i + 1).copied();
        let labial = next.is_some_and(|n| (0x2a..=0x2e).contains(&n));
        let nasal = match (s, next) {
            (Bengali, _) if o == 2 => "ng",
            (Telugu | Kannada | Malayalam, None) => "m",
            _ if labial => "m",
            _ => "n",
        };
        match o {
            0x01 | 0x02 => out.push(Unit::mute(nasal)),
            0x70 if s == Punjabi => out.push(Unit::mute(nasal)),
            0x71 if s == Punjabi => twice = true,
            0x03 => out.push(Unit::mute("h")),
            0x3c => {
                if let Some(u) = out.last_mut() {
                    u.at = dotted(u.at);
                    u.cons = consonant(s, u.at).unwrap_or_default().into();
                }
            }
            0x4d => {
                if let Some(u) = out.last_mut() {
                    u.vowel = Some("");
                }
            }
            0x4e if s == Bengali => out.push(Unit::mute("t")),
            0x50 => out.push(Unit::mute("om")),
            0x7a..=0x7f if s == Malayalam => {
                out.push(Unit::mute(
                    ["n", "n", "r", "l", "l", "k"][o as usize - 0x7a],
                ));
            }
            0x3e..=0x4c => {
                if let Some(u) = out.last_mut() {
                    u.vowel = vowel(o - 0x38);
                }
            }
            _ => {
                if let Some(v) = vowel(o) {
                    // „liye”, „chahiye”: między i a inną samogłoską słychać j
                    let glide = v != "i" && out.last().is_some_and(|u| u.vowel == Some("i"));
                    out.push(Unit {
                        at: o,
                        cons: if glide { "y" } else { "" }.into(),
                        vowel: Some(if s == Bengali && o == 5 { "o" } else { v }),
                    });
                } else if let Some(c) = consonant(s, o) {
                    let c = match out.last() {
                        // doczepione য czyta się jak j w „ja”
                        Some(u) if s == Bengali && o == 0x2f && !u.sounds() => "y",
                        _ => c,
                    };
                    let first = c.get(..1).filter(|_| std::mem::take(&mut twice));
                    out.push(Unit {
                        at: o,
                        cons: format!("{}{c}", first.unwrap_or("")),
                        vowel: None,
                    });
                }
            }
        }
    }
    out
}

/// „karna”, nie „karana”: w językach północy krótkie a znika na końcu słowa i między sylabami.
fn drop_silent(s: Script, u: &mut [Unit]) {
    for i in (1..u.len()).rev() {
        if u[i].vowel.is_some() {
            continue;
        }
        let after_vowel = u[i - 1].sounds();
        let silent = match u.get(i + 1) {
            Some(n) => after_vowel && !n.cons.is_empty() && n.sounds(),
            None if s == Bengali => after_vowel,
            None => after_vowel || !matches!(&*u[i].cons, "y" | "r" | "v"),
        };
        if silent {
            u[i].vowel = Some("");
        }
    }
}

/// Tamilski ma jedną literę na k i g; która to głoska, mówi sąsiedztwo.
fn voice(u: &mut [Unit]) {
    for i in 1..u.len() {
        let (head, tail) = u.split_at_mut(i);
        let (prev, cur) = (&mut head[i - 1], &mut tail[0]);
        if !prev.sounds() && prev.at == cur.at {
            match cur.at {
                0x1a => (prev.cons, cur.cons) = (String::new(), "ch".into()),
                0x31 => prev.cons = "t".into(),
                _ => {}
            }
            continue;
        }
        let nasal = !prev.sounds() && matches!(prev.at, 0x19 | 0x1e | 0x23 | 0x28 | 0x29 | 0x2e);
        if (prev.at, cur.at) == (0x29, 0x31) && nasal {
            prev.cons = "nd".into();
        }
        if !cur.sounds() || !(nasal || prev.sounds()) {
            continue;
        }
        let soft = match cur.at {
            0x15 => "g",
            0x1a if nasal => "j",
            0x1f => "d",
            0x24 => "dh",
            0x2a => "b",
            _ => continue,
        };
        cur.cons = soft.into();
    }
}

fn word(s: Script, w: &[u8]) -> String {
    let mut u = units(s, w);
    if s < Odia {
        drop_silent(s, &mut u);
    }
    if s == Tamil {
        voice(&mut u);
    }
    let mut out = String::new();
    for (i, x) in u.iter().enumerate() {
        let next = u.get(i + 1);
        // przed inną spółgłoską ñ to zwykłe n: „panchhi”
        let plain = x.at == 0x1e && !x.sounds();
        out += if plain { "n" } else { &x.cons };
        let short = s == Bengali
            || next.is_none_or(|n| n.cons.is_empty() && n.vowel.is_some_and(|v| v != "i"));
        out += match x.vowel {
            None if s == Bengali => "o",
            None => "a",
            Some("aa") if short => "a",
            Some(v) => v,
        };
    }
    if matches!(s, Hindi | Gujarati) {
        out = out.replace("jny", "gy");
    }
    out
}

pub fn latin(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run: Option<(Script, Vec<u8>)> = None;
    let close = |run: &mut Option<(Script, Vec<u8>)>, out: &mut String| {
        if let Some((s, w)) = run.take() {
            *out += &word(s, &w);
        }
    };
    for c in text.nfc() {
        // łączniki o zerowej szerokości tylko sterują kształtem liter
        if matches!(c, '\u{200c}' | '\u{200d}') {
            continue;
        }
        let letter = place(c).filter(|(_, o)| !matches!(o, 0x64..=0x6f));
        if let Some((s, o)) = letter {
            if run.as_ref().is_some_and(|r| r.0 != s) {
                close(&mut run, &mut out);
            }
            run.get_or_insert_with(|| (s, Vec::new())).1.push(o);
            continue;
        }
        close(&mut run, &mut out);
        out.push(match place(c) {
            Some((_, o @ 0x66..)) => (b'0' + o - 0x66) as char,
            Some(_) => '.',
            None => c,
        });
    }
    close(&mut run, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::latin;

    #[test]
    fn common_words_read_the_way_people_write_them() {
        for (text, want) in [
            ("तुम ही हो", "tum hi ho"),
            ("ज़िंदगी प्यार", "zindagi pyaar"),
            ("लड़की मतलब करना समझना", "ladki matlab karna samajhna"),
            ("धड़कन मोहब्बत दोस्त", "dhadkan mohabbat dost"),
            ("मित्र लिए जाओ न", "mitra liye jao na"),
            ("ज्ञान १२।", "gyaan 12."),
            ("আমি তোমাকে ভালোবাসি", "ami tomake bhalobasi"),
            ("আমার সোনার বাংলা কষ্ট", "amar sonar bangla koshto"),
            ("ਮੁੰਡਾ ਪੱਕਾ", "munda pakka"),
            ("પ્રેમ", "prem"),
            ("காதல் அம்மா", "kaadhal amma"),
            ("பச்சை காற்று என்று தங்கம்", "pachai kaatru endru thangam"),
            ("ప్రేమ ప్రాణం", "prema praanam"),
            ("ನನ್ನ ಪ್ರೀತಿ", "nanna prithi"),
            ("മലയാളം സംഗീതം അവൻ", "malayaalam sangitham avan"),
            ("hey जान!", "hey jaan!"),
        ] {
            assert_eq!(latin(text), want, "{text}");
        }
    }
}
