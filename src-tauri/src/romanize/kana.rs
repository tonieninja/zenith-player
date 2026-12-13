//! Z czytań w kanie: zapis łaciński (Hepburn) i podpisy nad kanji, jak w kuroshiro 1.0.1 (MIT).

use super::ja::Token;

pub fn is_kanji(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{20000}'..='\u{2a6df}')
}

fn is_kana(c: char) -> bool {
    matches!(c, '\u{3041}'..='\u{3096}' | '\u{30a1}'..='\u{30fc}')
}

fn is_japanese(c: char) -> bool {
    is_kana(c) || is_kanji(c)
}

// oba sylabariusze leżą w Unicode w tej samej kolejności, 96 znaków od siebie
fn katakana(c: char) -> char {
    match c {
        '\u{3041}'..='\u{3096}' => char::from_u32(c as u32 + 0x60).unwrap_or(c),
        c => c,
    }
}

fn hiragana(c: char) -> char {
    match c {
        '\u{30a1}'..='\u{30f6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        c => c,
    }
}

fn join(tokens: Vec<Token>, with_last: impl Fn(&mut Token, &Token) -> bool) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::with_capacity(tokens.len());
    for t in tokens {
        if out.last_mut().is_some_and(|last| with_last(last, &t)) {
            continue;
        }
        out.push(t);
    }
    out
}

/// Uzupełnia czytania i skleja końcówki, które słownik oddziela od czasownika.
pub fn patch(mut tokens: Vec<Token>) -> Vec<Token> {
    for t in &mut tokens {
        let japanese = t.surface.chars().any(is_japanese);
        t.reading = match t.reading.as_str() {
            r if japanese && !r.is_empty() => r.chars().map(katakana).collect(),
            _ if t.surface.chars().all(is_kana) => t.surface.chars().map(katakana).collect(),
            _ => t.surface.clone(),
        };
        if t.said.is_empty() {
            t.said = t.reading.clone();
        }
    }
    // 行こ + う czyta się długo: ikō
    let tokens = join(tokens, |last, t| {
        let long = t.pos == "助動詞" && matches!(t.surface.as_str(), "う" | "ウ");
        if !long || last.pos != "動詞" {
            return false;
        }
        last.surface.push_str(&t.surface);
        last.said.push('ー');
        last.reading.push('ウ');
        true
    });
    join(tokens, |last, t| {
        let cut = matches!(last.pos.as_str(), "動詞" | "形容詞")
            && last.surface.ends_with(['っ', 'ッ'])
            && last.surface.chars().nth(1).is_some();
        if cut {
            last.surface.push_str(&t.surface);
            last.said.push_str(&t.said);
            last.reading.push_str(&t.reading);
        }
        cut
    })
}

fn two(pair: &str) -> Option<&'static str> {
    Some(match pair {
        "キャ" => "kya",
        "キュ" => "kyu",
        "キョ" => "kyo",
        "シャ" => "sha",
        "シュ" => "shu",
        "ショ" => "sho",
        "チャ" => "cha",
        "チュ" => "chu",
        "チョ" => "cho",
        "ニャ" => "nya",
        "ニュ" => "nyu",
        "ニョ" => "nyo",
        "ヒャ" => "hya",
        "ヒュ" => "hyu",
        "ヒョ" => "hyo",
        "ミャ" => "mya",
        "ミュ" => "myu",
        "ミョ" => "myo",
        "リャ" => "rya",
        "リュ" => "ryu",
        "リョ" => "ryo",
        "ギャ" => "gya",
        "ギュ" => "gyu",
        "ギョ" => "gyo",
        "ジャ" | "ヂャ" => "ja",
        "ジュ" | "ヂュ" => "ju",
        "ジョ" | "ヂョ" => "jo",
        "ビャ" => "bya",
        "ビュ" => "byu",
        "ビョ" => "byo",
        "ピャ" => "pya",
        "ピュ" => "pyu",
        "ピョ" => "pyo",
        "イェ" => "ye",
        "ウィ" => "wi",
        "ウェ" => "we",
        "ウォ" => "wo",
        "ヴァ" => "va",
        "ヴィ" => "vi",
        "ヴェ" => "ve",
        "ヴォ" => "vo",
        "ヴュ" => "vyu",
        "ヴョ" => "vyo",
        "キェ" => "kye",
        "クァ" => "kwa",
        "クィ" => "kwi",
        "クェ" => "kwe",
        "クォ" => "kwo",
        "グァ" => "gwa",
        "グィ" => "gwi",
        "グェ" => "gwe",
        "グォ" => "gwo",
        "シェ" => "she",
        "ジェ" => "je",
        "チェ" => "che",
        "ツァ" => "tsa",
        "ツィ" => "tsi",
        "ツェ" => "tse",
        "ツォ" => "tso",
        "ティ" => "ti",
        "テュ" => "tyu",
        "ディ" => "di",
        "デュ" => "dyu",
        "トゥ" => "tu",
        "ドゥ" => "du",
        "ニェ" => "nye",
        "ヒェ" => "hye",
        "ファ" => "fa",
        "フィ" => "fi",
        "フェ" => "fe",
        "フォ" => "fo",
        "フュ" => "fyu",
        "フョ" => "fyo",
        _ => return None,
    })
}

fn one(c: char) -> Option<&'static str> {
    Some(match c {
        'ア' | 'ァ' => "a",
        'イ' | 'ィ' | 'ヰ' => "i",
        'ウ' | 'ゥ' => "u",
        'エ' | 'ェ' | 'ヱ' => "e",
        'オ' | 'ォ' | 'ヲ' => "o",
        'カ' | 'ヵ' => "ka",
        'キ' => "ki",
        'ク' => "ku",
        'ケ' | 'ヶ' => "ke",
        'コ' => "ko",
        'サ' => "sa",
        'シ' => "shi",
        'ス' => "su",
        'セ' => "se",
        'ソ' => "so",
        'タ' => "ta",
        'チ' => "chi",
        'ツ' => "tsu",
        'テ' => "te",
        'ト' => "to",
        'ナ' => "na",
        'ニ' => "ni",
        'ヌ' => "nu",
        'ネ' => "ne",
        'ノ' => "no",
        'ハ' => "ha",
        'ヒ' => "hi",
        'フ' => "fu",
        'ヘ' => "he",
        'ホ' => "ho",
        'マ' => "ma",
        'ミ' => "mi",
        'ム' => "mu",
        'メ' => "me",
        'モ' => "mo",
        'ヤ' | 'ャ' => "ya",
        'ユ' | 'ュ' => "yu",
        'ヨ' | 'ョ' => "yo",
        'ラ' => "ra",
        'リ' => "ri",
        'ル' => "ru",
        'レ' => "re",
        'ロ' => "ro",
        'ワ' | 'ヮ' => "wa",
        'ン' => "n",
        'ガ' => "ga",
        'ギ' => "gi",
        'グ' => "gu",
        'ゲ' => "ge",
        'ゴ' => "go",
        'ザ' => "za",
        'ジ' | 'ヂ' => "ji",
        'ズ' | 'ヅ' => "zu",
        'ゼ' => "ze",
        'ゾ' => "zo",
        'ダ' => "da",
        'デ' => "de",
        'ド' => "do",
        'バ' => "ba",
        'ビ' => "bi",
        'ブ' => "bu",
        'ベ' => "be",
        'ボ' => "bo",
        'パ' => "pa",
        'ピ' => "pi",
        'プ' => "pu",
        'ペ' => "pe",
        'ポ' => "po",
        'ヴ' => "vu",
        '\u{3000}' => " ",
        '“' | '”' | '「' | '」' => "\"",
        '’' => "'",
        '‘' => "`",
        '、' => ",",
        '。' => ".",
        '・' => "･",
        '￥' => "\\",
        _ => return None,
    })
}

fn romaji(kana: &str) -> String {
    let k: Vec<char> = kana.chars().map(katakana).collect();
    let mut out = String::new();
    let mut i = 0;
    while i < k.len() {
        let pair: String = k[i..].iter().take(2).collect();
        if let Some(s) = two(&pair) {
            out.push_str(s);
            i += 2;
            continue;
        }
        match (one(k[i]), k[i]) {
            (Some(s), _) => out.push_str(s),
            // znaki pełnej szerokości mają zwykłe odpowiedniki o stały krok dalej
            (None, c @ '！'..='～') => out.push(char::from_u32(c as u32 - 0xfee0).unwrap_or(c)),
            (None, c) => out.push(c),
        }
        // shin'ya, nie shinya: n przed samogłoską albo y to osobna sylaba
        let vowel = |c: &char| "アイウエオァィゥェォヤユヨャュョ".contains(*c);
        if k[i] == 'ン' && k.get(i + 1).is_some_and(vowel) {
            out.push('\'');
        }
        i += 1;
    }
    let mut doubled = String::with_capacity(out.len());
    let mut rest = out.chars().peekable();
    while let Some(c) = rest.next() {
        match rest.peek() {
            Some(n) if c == 'ッ' && n.is_ascii_lowercase() && !"aex".contains(*n) => {
                doubled.push(*n);
            }
            _ => doubled.push(c),
        }
    }
    let mut s = doubled;
    for (from, to) in [
        ("cc", "tc"),
        ("ッ", "tsu"),
        ("nm", "mm"),
        ("nb", "mb"),
        ("np", "mp"),
        ("aー", "ā"),
        ("iー", "ī"),
        ("uー", "ū"),
        ("eー", "ē"),
        ("oー", "ō"),
    ] {
        if s.contains(from) {
            s = s.replace(from, to);
        }
    }
    s
}

/// Słowa oddzielone spacjami.
pub fn latin(tokens: &[Token]) -> String {
    let words: Vec<String> = tokens
        .iter()
        .map(|t| {
            romaji(if t.surface.chars().any(is_japanese) {
                &t.said
            } else {
                &t.surface
            })
        })
        .collect();
    words.join(" ")
}

/// Kawałek linii i czytanie nad nim; kawałek bez kanji nie ma czytania.
pub type Piece = (String, Option<String>);

// kanji dostaje to, co zostaje z czytania po odjęciu kany: 食べ物 = た(べ)もの
fn fit(parts: &[(bool, Vec<char>)], reading: &[char]) -> Option<Vec<String>> {
    let Some(((kanji, part), rest)) = parts.split_first() else {
        return reading.is_empty().then(Vec::new);
    };
    if !kanji {
        let n = part.len();
        let same = reading.len() >= n
            && part
                .iter()
                .map(|c| hiragana(*c))
                .eq(reading[..n].iter().copied());
        return same.then(|| fit(rest, &reading[n..])).flatten();
    }
    // najdłuższe dopasowanie pierwsze, tak jak w wyrażeniu regularnym oryginału
    (1..=reading.len()).rev().find_map(|n| {
        let mut out = fit(rest, &reading[n..])?;
        out.insert(0, reading[..n].iter().collect());
        Some(out)
    })
}

fn word_pieces(t: &Token) -> Vec<Piece> {
    let reading: Vec<char> = t.reading.chars().map(hiragana).collect();
    let mut parts: Vec<(bool, Vec<char>)> = Vec::new();
    for c in t.surface.chars() {
        // 々 powtarza poprzednie kanji, więc czyta się razem z nim
        let kanji = is_kanji(c) || (c == '々' && parts.last().is_some_and(|p| p.0));
        match parts.last_mut() {
            Some((k, part)) if *k == kanji => part.push(c),
            _ => parts.push((kanji, vec![c])),
        }
    }
    let whole = || vec![(t.surface.clone(), Some(reading.iter().collect()))];
    if t.reading == t.surface || !parts.iter().any(|p| p.0) {
        return vec![(t.surface.clone(), None)];
    }
    let Some(mut read) = fit(&parts, &reading).map(Vec::into_iter) else {
        return whole();
    };
    parts
        .into_iter()
        .map(|(kanji, part)| {
            let said = if kanji { read.next() } else { None };
            (part.into_iter().collect(), said)
        })
        .collect()
}

/// Linia w kawałkach z czytaniem nad kanji; None, gdy nie ma czego podpisać.
pub fn furigana(tokens: &[Token]) -> Option<Vec<Piece>> {
    let mut out: Vec<Piece> = Vec::new();
    for (text, said) in tokens.iter().flat_map(word_pieces) {
        match out.last_mut() {
            Some((last, None)) if said.is_none() => last.push_str(&text),
            _ => out.push((text, said)),
        }
    }
    out.iter().any(|p| p.1.is_some()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(surface: &str, pos: &str, reading: &str, said: &str) -> Token {
        Token {
            surface: surface.into(),
            pos: pos.into(),
            reading: reading.into(),
            said: said.into(),
        }
    }

    #[test]
    fn kana_is_written_in_hepburn() {
        for (kana, want) in [
            ("ガッコー", "gakkō"),
            ("マッチャ", "matcha"),
            ("シンヤ", "shin'ya"),
            ("シンブン", "shimbun"),
            ("キョー", "kyō"),
            ("アッ", "atsu"),
            ("ヴァイオリン", "vaiorin"),
            ("ＡＢＣ１２！", "ABC12!"),
            ("「ソラ、」", "\"sora,\""),
        ] {
            assert_eq!(romaji(kana), want, "{kana}");
        }
    }

    #[test]
    fn endings_join_the_verb() {
        let out = patch(vec![
            token("行こ", "動詞", "イコ", "イコ"),
            token("う", "助動詞", "ウ", "ウ"),
        ]);
        assert_eq!(latin(&out), "ikō");
        let out = patch(vec![
            token("待っ", "動詞", "マッ", "マッ"),
            token("て", "助詞", "テ", "テ"),
        ]);
        assert_eq!(latin(&out), "matte");
        // słowo spoza słownika nie ma wymowy, a oryginał dopisywał tu „undefined”
        let out = patch(vec![
            token("待っ", "動詞", "マッ", "マッ"),
            token("ぴよ", "名詞", "", ""),
        ]);
        assert_eq!(latin(&out), "mappiyo");
    }

    #[test]
    fn readings_stand_only_over_kanji() {
        let piece = |a: &str, b: Option<&str>| (a.to_string(), b.map(str::to_string));
        let line = patch(vec![
            token("食べ物", "名詞", "タベモノ", "タベモノ"),
            token("は", "助詞", "ハ", "ワ"),
            token("<b>", "記号", "", ""),
            token("人々", "名詞", "ヒトビト", "ヒトビト"),
        ]);
        let want = [
            piece("食", Some("た")),
            piece("べ", None),
            piece("物", Some("もの")),
            piece("は<b>", None),
            piece("人々", Some("ひとびと")),
        ];
        assert_eq!(furigana(&line).unwrap(), want);
        assert_eq!(latin(&line[..2]), "tabemono wa");
        // kanji spoza słownika ma za czytanie samo siebie, więc zostaje bez podpisu
        assert_eq!(furigana(&patch(vec![token("龘", "名詞", "", "")])), None);
    }
}
