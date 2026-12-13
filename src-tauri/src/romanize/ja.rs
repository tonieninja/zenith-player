//! Podział japońskiego zdania na słowa z czytaniami; algorytm i słownik z kuromoji.js (Apache-2.0).

use std::io::Read;

/// Pliki słownika; nazwa i SHA-256, bo przychodzą z sieci.
pub const FILES: [(&str, &str); 11] = [
    (
        "base",
        "0803327762e1c93ca731e4319ab8343340f2806bb84941207782cde9d2d5a8eb",
    ),
    (
        "check",
        "193ae0035fff6fe812b58d9ee730e7a7d7ee601d918481ce51075c58114f6cc9",
    ),
    (
        "tid",
        "d43d831cb6fb0f0a411739cd287a6d5e998e121a8daca614df14a81a0dcac586",
    ),
    (
        "tid_pos",
        "60dbfc99a6ab993f30c5dab648bec6ad7f9aaefa5c14e1843837d95e509f8895",
    ),
    (
        "tid_map",
        "33efd5ffd87a70f669add093fa39dee44341d58f940844ef107c8fd98bb795b2",
    ),
    (
        "cc",
        "02b7631be0d4de3a1a75cd9f9cc51536e4f94c9e6b389b813e06ba0f6e7de765",
    ),
    (
        "unk",
        "f7f991cdeb9bfd3e9c0e4577cc50ee0815a11c508cccd444a9d3ab3c81521100",
    ),
    (
        "unk_pos",
        "5b183a29f281acc7e0542beca47b83f7985047c0a2d27e78a66f32276be5ad11",
    ),
    (
        "unk_map",
        "6df12460e5477230bb6fd9641def918b699fc0a8868016b6c9f794488630509b",
    ),
    (
        "unk_char",
        "9a8e86fd9aff32d323fbb59f5a7006f05927a11f8173c90712cc56293aeb3225",
    ),
    (
        "unk_invoke",
        "6b210889548457c3006913afd12c8b525562255f2709e404604be9614a25e94c",
    ),
];

// największy plik, tid_pos, ma po rozpakowaniu 42 MB
const MAX_FILE: u64 = 64 << 20;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Token {
    pub surface: String,
    /// Część mowy po japońsku, na przykład 動詞.
    pub pos: String,
    pub reading: String,
    pub said: String,
}

/// Wpisy słownika: po 10 bajtów (lewy i prawy kontekst, koszt, adres opisu), opisy osobno.
struct Entries {
    table: Vec<u8>,
    notes: Vec<u8>,
    // kolejne grupy: numer słowa, liczba wpisów, wpisy; `groups` pamięta, gdzie się zaczynają
    map: Vec<u32>,
    groups: Vec<u32>,
}

/// Rodzaj znaku, od którego zależy podział słów spoza słownika.
struct Class {
    always: bool,
    grouped: bool,
}

pub struct Dict {
    base: Vec<i32>,
    check: Vec<i32>,
    known: Entries,
    unknown: Entries,
    costs: Vec<i16>,
    class_of: Vec<u8>,
    classes: Vec<Class>,
}

struct Node {
    entry: u32,
    known: bool,
    start: usize,
    end: usize,
    right: i16,
    total: i64,
    prev: usize,
}

fn u32s(b: &[u8]) -> impl Iterator<Item = u32> + '_ {
    b.as_chunks().0.iter().map(|c| u32::from_le_bytes(*c))
}

impl Entries {
    // pliki są dopełnione zerami do pełnych megabajtów
    fn new(mut table: Vec<u8>, mut notes: Vec<u8>, map: &[u8]) -> Self {
        for b in [&mut table, &mut notes] {
            let used = b.iter().rposition(|x| *x != 0).map_or(0, |i| i + 1);
            b.resize(used + 10, 0);
            b.shrink_to_fit();
        }
        let map: Vec<u32> = u32s(map).collect();
        let mut groups = Vec::new();
        let mut at = 1;
        while let Some([key, count]) = map.get(at..at + 2) {
            let (key, count) = (*key as usize, *count as usize);
            if count > 0 && key < map.len() {
                groups.resize(groups.len().max(key + 1), 0);
                groups[key] = at as u32 + 1;
            }
            at += 2 + count;
        }
        Self {
            table,
            notes,
            map,
            groups,
        }
    }

    fn of(&self, key: u32) -> &[u32] {
        let at = self.groups.get(key as usize).map_or(0, |g| *g as usize);
        let count = self.map.get(at).map_or(0, |c| *c as usize);
        // pierwsza liczba w pliku to rozmiar, więc grupa nigdy nie leży pod zerem
        match at {
            0 => &[],
            _ => self.map.get(at + 1..at + 1 + count).unwrap_or(&[]),
        }
    }

    fn short(&self, at: usize) -> i16 {
        match self.table.get(at..at + 2) {
            Some(b) => i16::from_le_bytes([b[0], b[1]]),
            None => 0,
        }
    }

    // opis to „słowo,część mowy,…,czytanie,wymowa”; słowo znamy z tekstu i samo może być przecinkiem
    fn note(&self, entry: u32, surface: &str) -> Option<Vec<&str>> {
        let at = entry as usize + 6;
        let at = u32s(self.table.get(at..at + 4)?).next()? as usize;
        let rest = self.notes.get(at..)?;
        let end = rest.iter().position(|b| *b == 0).unwrap_or(rest.len());
        let note = std::str::from_utf8(&rest[..end]).ok()?;
        let note = note.strip_prefix(surface).unwrap_or(note);
        Some(note.split(',').skip(1).collect())
    }
}

impl Dict {
    /// `read` oddaje spakowaną zawartość pliku o podanej nazwie.
    pub fn load(read: impl Fn(&str) -> std::io::Result<Vec<u8>>) -> std::io::Result<Self> {
        let open = |name: &str| {
            let mut out = Vec::new();
            flate2::read::GzDecoder::new(&read(name)?[..])
                .take(MAX_FILE)
                .read_to_end(&mut out)?;
            Ok::<_, std::io::Error>(out)
        };
        let signed = |b: Vec<u8>| u32s(&b).map(|n| n as i32).collect::<Vec<i32>>();
        let mut classes = Vec::new();
        let kinds = open("unk_invoke")?;
        let mut at = 0;
        // zapis rodzaju: zawsze, grupuj, długość (4 bajty), nazwa zakończona zerem
        while let Some([always, grouped, _, _, _, _, name @ ..]) = kinds.get(at..) {
            if name.first().is_none_or(|b| *b == 0) {
                break;
            }
            classes.push(Class {
                always: *always == 1,
                grouped: *grouped == 1,
            });
            at += 7 + name.iter().position(|b| *b == 0).unwrap_or(name.len());
        }
        let cc = open("cc")?;
        Ok(Self {
            base: signed(open("base")?),
            check: signed(open("check")?),
            known: Entries::new(open("tid")?, open("tid_pos")?, &open("tid_map")?),
            unknown: Entries::new(open("unk")?, open("unk_pos")?, &open("unk_map")?),
            costs: cc
                .as_chunks()
                .0
                .iter()
                .map(|c| i16::from_le_bytes(*c))
                .collect(),
            class_of: open("unk_char")?,
            classes,
        })
    }

    fn step(&self, parent: usize, code: u8) -> Option<usize> {
        let child = usize::try_from(*self.base.get(parent)? as i64 + code as i64).ok()?;
        (self.check.get(child).copied() == i32::try_from(parent).ok()).then_some(child)
    }

    // słowa ze słownika, od których zaczyna się tekst: długość w bajtach i numer
    fn prefixes<'a>(&'a self, text: &'a str) -> impl Iterator<Item = (usize, u32)> + 'a {
        let mut node = Some(0);
        text.bytes().enumerate().filter_map(move |(i, b)| {
            node = node.and_then(|n| self.step(n, b));
            let end = self.step(node?, 0)?;
            Some((
                i + 1,
                u32::try_from(-(*self.base.get(end)? as i64) - 1).ok()?,
            ))
        })
    }

    fn class(&self, c: char) -> usize {
        self.class_of
            .get(c as usize)
            .map_or(0, |c| *c as usize)
            .min(self.classes.len().saturating_sub(1))
    }

    fn cost(&self, right: i16, left: i16) -> i64 {
        let width = self.costs.get(1).map_or(0, |w| *w as i64);
        let at = right as i64 * width + left as i64 + 2;
        let cost = usize::try_from(at).ok().and_then(|i| self.costs.get(i));
        cost.map_or(0, |c| *c as i64)
    }

    /// Najtańszy podział zdania (algorytm Viterbiego).
    fn sentence(&self, text: &str, out: &mut Vec<Token>) {
        let mut nodes = vec![Node {
            entry: 0,
            known: false,
            start: 0,
            end: 0,
            right: 0,
            total: 0,
            prev: 0,
        }];
        let mut ending: Vec<Vec<usize>> = vec![Vec::new(); text.len() + 1];
        ending[0].push(0);
        let cheapest = |nodes: &[Node], before: &[usize], left: i16| {
            let cost = |n: &usize| nodes[*n].total + self.cost(nodes[*n].right, left);
            // przy remisie wygrywa pierwszy, tak jak w oryginale
            before.iter().map(|n| (cost(n), *n)).min_by_key(|(c, _)| *c)
        };
        for (at, c) in text.char_indices() {
            if ending[at].is_empty() {
                continue;
            }
            let before = std::mem::take(&mut ending[at]);
            let mut add = |entries: &Entries, known: bool, key: u32, len: usize| {
                for entry in entries.of(key) {
                    let i = *entry as usize;
                    let Some((total, prev)) = cheapest(&nodes, &before, entries.short(i)) else {
                        continue;
                    };
                    ending[at + len].push(nodes.len());
                    nodes.push(Node {
                        entry: *entry,
                        known,
                        start: at,
                        end: at + len,
                        right: entries.short(i + 2),
                        total: total + entries.short(i + 4) as i64,
                        prev,
                    });
                }
            };
            let tail = &text[at..];
            let mut found = false;
            for (len, id) in self.prefixes(tail) {
                found = true;
                add(&self.known, true, id, len);
            }
            let class = self.class(c);
            let kind = self.classes.get(class);
            if !found || kind.is_some_and(|k| k.always) {
                let same = |x: &char| self.class(*x) == class;
                let len = if kind.is_some_and(|k| k.grouped) {
                    tail.chars().take_while(same).map(char::len_utf8).sum()
                } else {
                    c.len_utf8()
                };
                add(&self.unknown, false, class as u32, len);
            }
        }
        let Some((_, mut n)) = cheapest(&nodes, &ending[text.len()], 0) else {
            return;
        };
        let first = out.len();
        while n != 0 {
            let node = &nodes[n];
            let surface = &text[node.start..node.end];
            let entries = if node.known {
                &self.known
            } else {
                &self.unknown
            };
            let note = entries.note(node.entry, surface).unwrap_or_default();
            // opis słowa spoza słownika nie ma czytania
            let field = |i: usize| note.get(i).copied().unwrap_or_default().to_string();
            out.push(Token {
                surface: surface.into(),
                pos: field(0),
                reading: field(7),
                said: field(8),
            });
            n = node.prev;
        }
        out[first..].reverse();
    }

    pub fn tokens(&self, text: &str) -> Vec<Token> {
        let mut out = Vec::new();
        for part in text.split_inclusive(['、', '。']) {
            self.sentence(part, &mut out);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn bytes(n: &[i32]) -> Vec<u8> {
        n.iter().flat_map(|n| n.to_le_bytes()).collect()
    }

    // wpisy (klucz, opis, koszt) w układzie plików kuromoji
    fn entries(list: &[(u32, &str, i16)]) -> [Vec<u8>; 3] {
        let (mut table, mut notes, mut map) = (vec![], vec![], vec![list.len() as i32]);
        for (key, note, cost) in list {
            map.extend([*key as i32, 1, table.len() as i32]);
            table.extend([0, 0, 0, 0]);
            table.extend(cost.to_le_bytes());
            table.extend((notes.len() as u32).to_le_bytes());
            notes.extend(note.bytes().chain([0]));
        }
        [table, notes, bytes(&map)]
    }

    /// Mały słownik; każdy węzeł drzewa ma własny blok 256 miejsc.
    fn dict() -> Dict {
        let words = [
            (0, "東,名詞,*,*,*,*,*,東,ヒガシ,ヒガシ", 500),
            (1, "京,名詞,*,*,*,*,*,京,キョウ,キョー", 500),
            (2, "東京,名詞,*,*,*,*,*,東京,トウキョウ,トーキョー", 700),
            (3, "は,助詞,*,*,*,*,*,は,ハ,ワ", 100),
        ];
        let (mut base, mut check) = (vec![0; 256 * 64], vec![-1; 256 * 64]);
        base[0] = 256;
        let mut free = 512;
        for (id, note, _) in &words {
            let mut at = 0usize;
            for b in note.split(',').next().unwrap().bytes().chain([0]) {
                let child = base[at] as usize + b as usize;
                if check[child] == -1 {
                    check[child] = at as i32;
                    base[child] = if b == 0 { -(*id as i32) - 1 } else { free };
                    free += 256;
                }
                at = child;
            }
        }
        // rodzaje znaków: 0 zwykłe po jednym, 1 litery łacińskie łączone w całość
        let mut class_of = vec![0u8; 0x10000];
        class_of[b'a' as usize..=b'z' as usize].fill(1);
        let [tid, tid_pos, tid_map] = entries(&words);
        let [unk, unk_pos, unk_map] =
            entries(&[(0, "DEFAULT,記号,*", 3000), (1, "ALPHA,名詞,*", 3000)]);
        let files = [
            ("base", bytes(&base)),
            ("check", bytes(&check)),
            ("tid", tid),
            ("tid_pos", tid_pos),
            ("tid_map", tid_map),
            ("cc", vec![1, 0, 1, 0, 0, 0]),
            ("unk", unk),
            ("unk_pos", unk_pos),
            ("unk_map", unk_map),
            ("unk_char", class_of),
            (
                "unk_invoke",
                b"\0\0\0\0\0\0DEFAULT\0\x01\x01\0\0\0\0ALPHA\0\0\0\0".to_vec(),
            ),
        ];
        Dict::load(|name| {
            let file = files.iter().find(|f| f.0 == name).expect(name);
            let mut out = flate2::write::GzEncoder::new(Vec::new(), Default::default());
            out.write_all(&file.1)?;
            out.finish()
        })
        .unwrap()
    }

    #[test]
    fn the_cheapest_split_wins() {
        let words: Vec<(String, String)> = dict()
            .tokens("東京は、東abc?京")
            .into_iter()
            .map(|t| (t.surface, t.said))
            .collect();
        let want = [
            ("東京", "トーキョー"),
            ("は", "ワ"),
            ("、", ""),
            ("東", "ヒガシ"),
            ("abc", ""),
            ("?", ""),
            ("京", "キョー"),
        ];
        assert_eq!(words, want.map(|(a, b)| (a.to_string(), b.to_string())));
    }

    #[test]
    fn a_damaged_file_is_an_error() {
        assert!(Dict::load(|_| Ok(b"not gzip".to_vec())).is_err());
    }
}
