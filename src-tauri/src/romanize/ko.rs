//! Koreański według zasad wymowy z es-hangul 2.4.0 (MIT): najpierw zapis fonetyczny, potem litery.

const CHO: &str = "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ";
const JUNG: &str = "ㅏㅐㅑㅒㅓㅔㅕㅖㅗㅘㅙㅚㅛㅜㅝㅞㅟㅠㅡㅢㅣ";
// spacja to brak spółgłoski na końcu sylaby
const JONG: &str = " ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ";
const NONE: char = ' ';

// wyjątki zapisane tak, jak się je wymawia
const EXCEPTIONS: [(&str, &str); 6] = [
    ("베갯잇", "베갠닏"),
    ("깻잎", "깬닙"),
    ("나뭇잎", "나문닙"),
    ("도리깻열", "도리깬녈"),
    ("뒷윷", "뒨뉻"),
    ("전역", "저녁"),
];
const LETTER_NAMES: [&str; 7] = ["기역", "니은", "리을", "미음", "비읍", "시옷", "이응"];
const SOFT_LETTER_NAMES: [&str; 7] = ["디귿", "지읒", "치읓", "키읔", "티읕", "피읖", "히읗"];

#[derive(Clone, Copy)]
struct Syllable {
    cho: char,
    jung: char,
    jong: char,
}

fn split(c: char) -> Option<Syllable> {
    let n = (c as u32)
        .checked_sub('가' as u32)
        .filter(|n| *n < 11_172)? as usize;
    Some(Syllable {
        cho: CHO.chars().nth(n / 588)?,
        jung: JUNG.chars().nth(n / 28 % 21)?,
        jong: JONG.chars().nth(n % 28)?,
    })
}

/// Dwuznak na końcu sylaby: co zostaje i co przechodzi do następnej.
fn pair(jong: char) -> Option<(char, char)> {
    Some(match jong {
        'ㄳ' => ('ㄱ', 'ㅅ'),
        'ㄵ' => ('ㄴ', 'ㅈ'),
        'ㄶ' => ('ㄴ', 'ㅎ'),
        'ㄺ' => ('ㄹ', 'ㄱ'),
        'ㄻ' => ('ㄹ', 'ㅁ'),
        'ㄼ' => ('ㄹ', 'ㅂ'),
        'ㄽ' => ('ㄹ', 'ㅅ'),
        'ㄾ' => ('ㄹ', 'ㅌ'),
        'ㄿ' => ('ㄹ', 'ㅍ'),
        'ㅀ' => ('ㄹ', 'ㅎ'),
        'ㅄ' => ('ㅂ', 'ㅅ'),
        _ => return None,
    })
}

fn without_h(jong: char) -> char {
    match jong {
        'ㅎ' => NONE,
        'ㄶ' => 'ㄴ',
        'ㅀ' => 'ㄹ',
        j => j,
    }
}

// nazwy liter czyta się inaczej, niż wynika z łączenia sylab
fn letter_names(cur: &mut Syllable, next: &mut Syllable, word: &[char], i: usize) {
    if cur.jong == NONE || next.cho != 'ㅇ' {
        return;
    }
    let Some(two) = i.checked_sub(1).and_then(|p| word.get(p..=i)) else {
        return;
    };
    let is = |names: &[&str]| names.iter().any(|n| n.chars().eq(two.iter().copied()));
    if is(&SOFT_LETTER_NAMES) {
        next.cho = match cur.jong {
            'ㅋ' => 'ㄱ',
            'ㅍ' => 'ㅂ',
            _ => 'ㅅ',
        };
        cur.jong = NONE;
    } else if is(&LETTER_NAMES) {
        next.cho = cur.jong;
        if cur.jong != 'ㅇ' {
            cur.jong = NONE;
        }
    }
}

// § 17: ㄷ i ㅌ przed ㅣ
fn palatal(cur: &mut Syllable, next: &mut Syllable) {
    if next.jung != 'ㅣ' {
        return;
    }
    match (next.cho, cur.jong) {
        ('ㅇ', 'ㄷ') => (next.cho, cur.jong) = ('ㅈ', NONE),
        ('ㅇ', 'ㅌ') => (next.cho, cur.jong) = ('ㅊ', NONE),
        ('ㅇ', 'ㄾ') => (next.cho, cur.jong) = ('ㅊ', 'ㄹ'),
        ('ㅎ', 'ㄷ') => (next.cho, cur.jong) = ('ㅊ', NONE),
        _ => {}
    }
}

// dodatkowe ㄴ albo ㄹ przed samogłoską z j
fn inserted_n(cur: &mut Syllable, next: &mut Syllable) {
    if cur.jong == NONE || next.cho != 'ㅇ' || !"ㅑㅕㅛㅠㅣㅒㅖ".contains(next.jung) {
        return;
    }
    let double = pair(cur.jong);
    if next.jung == 'ㅣ' && next.jong == NONE && double.is_none() {
        return;
    }
    if "ㅏㅐㅓㅔㅗㅜ".contains(cur.jung) {
        if "ㄱㄴㄷㅁㅂㅇ".contains(cur.jong) {
            next.cho = 'ㄴ';
            if cur.jong == 'ㄱ' {
                cur.jong = 'ㅇ';
            }
        } else if cur.jong == 'ㄹ' {
            next.cho = 'ㄹ';
        }
    } else if let Some((stays, moves)) = double {
        cur.jong = match cur.jong {
            'ㄺ' | 'ㄻ' => moves,
            _ => stays,
        };
    } else {
        next.cho = cur.jong;
    }
}

// § 18: spółgłoska przed ㄴ i ㅁ staje się nosowa
fn nasal(cur: &mut Syllable, next: Syllable) {
    if !"ㄴㅁ".contains(next.cho) {
        return;
    }
    cur.jong = match cur.jong {
        'ㄱ' | 'ㄲ' | 'ㅋ' | 'ㄳ' | 'ㄺ' => 'ㅇ',
        'ㄷ' | 'ㅅ' | 'ㅆ' | 'ㅈ' | 'ㅊ' | 'ㅌ' | 'ㅎ' => 'ㄴ',
        'ㅂ' | 'ㅍ' | 'ㄼ' | 'ㄿ' | 'ㅄ' => 'ㅁ',
        j => j,
    };
}

// § 12: ㅎ łączy się z sąsiadem albo znika
fn aspirated(cur: &mut Syllable, next: Option<&mut Syllable>) {
    let Some(next) = next else {
        cur.jong = without_h(cur.jong);
        return;
    };
    if matches!(cur.jong, 'ㅎ' | 'ㄶ' | 'ㅀ') {
        next.cho = match next.cho {
            'ㄱ' => 'ㅋ',
            'ㄷ' => 'ㅌ',
            'ㅈ' => 'ㅊ',
            'ㅅ' => 'ㅆ',
            c => c,
        };
        cur.jong = without_h(cur.jong);
    }
    if next.cho == 'ㅎ' {
        let (cho, jong) = match cur.jong {
            'ㄱ' => ('ㅋ', NONE),
            'ㄺ' => ('ㅋ', 'ㄹ'),
            'ㄷ' | 'ㅅ' | 'ㅆ' | 'ㅊ' | 'ㅌ' => ('ㅌ', NONE),
            'ㅂ' => ('ㅍ', NONE),
            'ㄼ' => ('ㅍ', 'ㄹ'),
            'ㅈ' => ('ㅊ', NONE),
            'ㄵ' => ('ㅊ', 'ㄴ'),
            _ => return,
        };
        (next.cho, cur.jong) = (cho, jong);
    }
}

// § 13 i 14: końcowa spółgłoska przechodzi na początek następnej sylaby
fn carried_over(cur: &mut Syllable, next: &mut Syllable) {
    if next.cho != 'ㅇ' || matches!(cur.jong, NONE | 'ㅇ') {
        return;
    }
    (cur.jong, next.cho) = match pair(cur.jong) {
        Some((stays, 'ㅅ')) => (stays, 'ㅆ'),
        Some((stays, moves)) => (stays, moves),
        None => (NONE, cur.jong),
    };
}

// § 9–11: na końcu sylaby brzmi tylko siedem spółgłosek
fn closing(jong: char) -> char {
    match jong {
        'ㄲ' | 'ㅋ' | 'ㄳ' | 'ㄺ' => 'ㄱ',
        'ㅅ' | 'ㅆ' | 'ㅈ' | 'ㅊ' | 'ㅌ' => 'ㄷ',
        'ㅍ' | 'ㅄ' | 'ㄿ' => 'ㅂ',
        'ㄵ' => 'ㄴ',
        'ㄼ' | 'ㄽ' | 'ㄾ' => 'ㄹ',
        'ㄻ' => 'ㅁ',
        j => j,
    }
}

fn spoken(word: &[char]) -> Vec<Result<Syllable, char>> {
    let mut all: Vec<Syllable> = word.iter().filter_map(|c| split(*c)).collect();
    for i in 0..all.len() {
        let (head, tail) = all.split_at_mut(i + 1);
        let cur = &mut head[i];
        let mut next = tail.first_mut();
        if let Some(next) = next.as_deref_mut() {
            letter_names(cur, next, word, i);
            palatal(cur, next);
            // § 19: ㄹ po nosowej i zwartej
            if "ㅁㅇㄱㅂ".contains(cur.jong) && next.cho == 'ㄹ' {
                next.cho = 'ㄴ';
            }
            inserted_n(cur, next);
            nasal(cur, *next);
            // § 20: ㄴ obok ㄹ
            if cur.jong == 'ㄴ' && next.cho == 'ㄹ' {
                cur.jong = 'ㄹ';
            }
            if next.cho == 'ㄴ' && matches!(cur.jong, 'ㄹ' | 'ㅀ' | 'ㄾ') {
                next.cho = 'ㄹ';
            }
        }
        aspirated(cur, next.as_deref_mut());
        if let Some(next) = next {
            carried_over(cur, next);
        }
        cur.jong = closing(cur.jong);
    }
    let mut all = all.into_iter();
    word.iter()
        .map(|c| split(*c).and_then(|_| all.next()).ok_or(*c))
        .collect()
}

fn onset(c: char) -> Option<&'static str> {
    Some(match c {
        'ㄱ' => "g",
        'ㄲ' => "kk",
        'ㅋ' => "k",
        'ㄷ' => "d",
        'ㄸ' => "tt",
        'ㅌ' => "t",
        'ㅂ' => "b",
        'ㅃ' => "pp",
        'ㅍ' => "p",
        'ㅈ' => "j",
        'ㅉ' => "jj",
        'ㅊ' => "ch",
        'ㅅ' => "s",
        'ㅆ' => "ss",
        'ㅎ' => "h",
        'ㄴ' => "n",
        'ㅁ' => "m",
        'ㅇ' => "",
        'ㄹ' => "r",
        _ => return None,
    })
}

fn vowel(c: char) -> Option<&'static str> {
    Some(match c {
        'ㅏ' => "a",
        'ㅓ' => "eo",
        'ㅗ' => "o",
        'ㅜ' => "u",
        'ㅡ' => "eu",
        'ㅣ' => "i",
        'ㅐ' => "ae",
        'ㅔ' => "e",
        'ㅚ' => "oe",
        'ㅟ' => "wi",
        'ㅑ' => "ya",
        'ㅕ' => "yeo",
        'ㅛ' => "yo",
        'ㅠ' => "yu",
        'ㅒ' => "yae",
        'ㅖ' => "ye",
        'ㅘ' => "wa",
        'ㅙ' => "wae",
        'ㅝ' => "wo",
        'ㅞ' => "we",
        'ㅢ' => "ui",
        _ => return None,
    })
}

fn coda(c: char) -> &'static str {
    match c {
        'ㄱ' => "k",
        'ㄴ' => "n",
        'ㄷ' => "t",
        'ㄹ' => "l",
        'ㅁ' => "m",
        'ㅂ' => "p",
        'ㅇ' => "ng",
        _ => "",
    }
}

pub fn romanize(text: &str) -> String {
    let exception = EXCEPTIONS.iter().find(|(word, _)| *word == text);
    let spelled: Vec<Result<Syllable, char>> = match exception {
        Some((_, said)) => said.chars().map(|c| split(c).ok_or(c)).collect(),
        None => {
            let mut out = Vec::new();
            for (i, word) in text.split(' ').enumerate() {
                if i > 0 {
                    out.push(Err(' '));
                }
                out.extend(spoken(&word.chars().collect::<Vec<_>>()));
            }
            out
        }
    };
    let mut out = String::new();
    let mut after_l = false;
    for s in spelled {
        match s {
            Ok(s) => {
                out.push_str(match s.cho {
                    'ㄹ' if after_l => "l",
                    c => onset(c).unwrap_or_default(),
                });
                out.push_str(vowel(s.jung).unwrap_or_default());
                out.push_str(coda(s.jong));
                after_l = s.jong == 'ㄹ';
            }
            // same litery, na przykład ㅋㅋㅋ
            Err(c) => {
                match vowel(c).or_else(|| onset(c)) {
                    Some(s) => out.push_str(s),
                    None => out.push(c),
                }
                after_l = false;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::romanize;

    #[test]
    fn words_are_written_the_way_they_are_said() {
        // przykłady z opisu zasad wymowy Narodowego Instytutu Języka Koreańskiego
        for (text, want) in [
            ("안녕하세요", "annyeonghaseyo"),
            ("사랑해요", "saranghaeyo"),
            ("백마", "baengma"),
            ("신라", "silla"),
            ("왕십리", "wangsimni"),
            ("같이", "gachi"),
            ("좋고", "joko"),
            ("놓다", "nota"),
            ("값이", "gapssi"),
            ("읽어", "ilgeo"),
            ("닭", "dak"),
            ("깻잎", "kkaennip"),
            ("서울 2024!", "seoul 2024!"),
            ("ㅋㅋ ㅠㅠ", "kk yuyu"),
        ] {
            assert_eq!(romanize(text), want, "{text}");
        }
    }
}
