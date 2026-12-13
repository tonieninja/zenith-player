//! Chiński w pinyinie z tonami, słowo po słowie jak w pinyin-pro 3.29.5 (MIT).

use std::collections::HashMap;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

const DATA: &str = include_str!("pinyin.txt");
const LONGEST: usize = 5;

/// Logarytmy prawdopodobieństw: wyrażenie ze słownika, liczebnik i znak czytany osobno.
const WORD: f64 = -7.698_97;
const NUMERAL: f64 = -12.0;
const SINGLE: f64 = -13.0;

pub struct Pinyin {
    chars: HashMap<char, &'static str>,
    words: HashMap<&'static str, (f64, &'static str)>,
}

// ton zapisany nad samogłoską: 1–4, a 0 to ton neutralny
fn tone(syllable: &str) -> u8 {
    syllable
        .nfd()
        .find_map(|c| match c {
            '\u{304}' => Some(1),
            '\u{301}' => Some(2),
            '\u{30c}' => Some(3),
            '\u{300}' => Some(4),
            _ => None,
        })
        .unwrap_or(0)
}

fn toneless(syllable: &str) -> String {
    let bare = |c: &char| !is_combining_mark(*c) || *c == '\u{308}' || *c == '\u{302}';
    syllable.nfd().filter(bare).nfc().collect()
}

impl Pinyin {
    pub fn load() -> Self {
        let mut chars = HashMap::with_capacity(22_000);
        let mut words = HashMap::with_capacity(4_500);
        let mut part = 0;
        for line in DATA.lines() {
            if line.starts_with('#') {
                part += 1;
                continue;
            }
            let Some((a, b)) = line.split_once(' ') else {
                continue;
            };
            if part == 1 {
                chars.extend(b.chars().map(|c| (c, a)));
            } else {
                words.insert(a, (if part == 2 { WORD } else { NUMERAL }, b));
            }
        }
        Self { chars, words }
    }

    fn single(&self, c: char) -> String {
        self.chars
            .get(&c)
            .map_or_else(|| c.to_string(), |p| p.to_string())
    }

    /// Znak czytany osobno; 一 i 不 zmieniają ton zależnie od sąsiadów.
    fn alone(&self, run: &[char], i: usize) -> String {
        let known = |c: &&char| self.chars.contains_key(c);
        let c = run[i];
        let prev = i.checked_sub(1).map(|p| &run[p]).filter(known);
        let next = run.get(i + 1);
        match c {
            '々' => return prev.map_or_else(|| "tóng".into(), |p| self.single(*p)),
            '了' if prev.is_none() => return "liǎo".into(),
            '一' | '不' => {}
            _ => return self.single(c),
        }
        if prev.is_some() && prev == next {
            return toneless(&self.single(c));
        }
        let keeps = if c == '一' {
            "的而之后也还是"
        } else {
            "的而之后也还地"
        };
        let next = next
            .filter(known)
            .filter(|n| !keeps.contains(**n))
            .map(|n| tone(&self.single(*n)));
        match (c, next) {
            ('不', Some(4)) => "bú".into(),
            ('一', Some(4)) => "yí".into(),
            ('一', Some(1..=3)) => "yì".into(),
            _ => self.single(c),
        }
    }

    /// Najbardziej prawdopodobny podział na wyrażenia; przy remisie wygrywa krótsze wyrażenie z przodu.
    pub fn read(&self, text: &str) -> String {
        let run: Vec<char> = text.chars().collect();
        let mut at: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        at.push(text.len());
        let n = run.len();
        // best[i]: wynik od znaku i do końca oraz wyrażenie, które się w nim zaczyna
        let mut best: Vec<(f64, Option<(usize, &str)>)> = vec![(0.0, None); n + 1];
        for i in (0..n).rev() {
            let mut top = (f64::NEG_INFINITY, None);
            for len in (2..=LONGEST.min(n - i)).rev() {
                if let Some((p, said)) = self.words.get(&text[at[i]..at[i + len]]) {
                    let sum = p + best[i + len].0;
                    if sum > top.0 - 1e-6 {
                        top = (sum, Some((len, *said)));
                    }
                }
            }
            let lone = SINGLE + best[i + 1].0;
            best[i] = if lone > top.0 - 1e-6 {
                (lone, None)
            } else {
                top
            };
        }
        let mut out: Vec<String> = Vec::with_capacity(n);
        let mut i = 0;
        while i < n {
            if let Some((len, said)) = best[i].1 {
                out.push(said.into());
                i += len;
            } else {
                out.push(self.alone(&run, i));
                i += 1;
            }
        }
        out.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_change_the_reading_of_single_characters() {
        let p = Pinyin::load();
        for (text, want) in [
            ("我爱你", "wǒ ài nǐ"),
            ("银行", "yín háng"),
            ("行人", "xíng rén"),
            ("重庆", "chóng qìng"),
            ("重要", "zhòng yào"),
            ("音乐", "yīn yuè"),
            ("快乐", "kuài lè"),
            ("民以食为天", "mín yǐ shí wéi tiān"),
        ] {
            assert_eq!(p.read(text), want, "{text}");
        }
    }

    #[test]
    fn yi_and_bu_follow_the_next_tone() {
        let p = Pinyin::load();
        for (text, want) in [
            ("一个", "yí gè"),
            ("一天", "yì tiān"),
            ("不去", "bú qù"),
            ("不来", "bù lái"),
            ("看一看", "kàn yi kàn"),
            ("十一", "shí yī"),
        ] {
            assert_eq!(p.read(text), want, "{text}");
        }
    }

    #[test]
    fn every_word_has_one_syllable_per_character() {
        let p = Pinyin::load();
        assert!(p.chars.len() > 21_000 && p.words.len() > 4_000);
        for (word, (_, said)) in &p.words {
            assert_eq!(word.chars().count(), said.split(' ').count(), "{word}");
            assert!(word.chars().count() <= LONGEST, "{word}");
        }
    }
}
