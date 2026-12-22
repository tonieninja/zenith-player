// Długi tekst o stałej szerokości znaku (dziennik, licencje): łamie go Rust, a okno dostaje tylko linie wokół widoku.
use crate::ui::MonoLine;
use slint::{ModelRc, VecModel};

const WINDOW: usize = 96;
// zapas nad widokiem, żeby przewijanie nie podmieniało modelu co linię
const MARGIN: usize = 24;

#[derive(Default)]
pub struct Mono {
    // numer części i zakres bajtów linii; sam tekst zostaje u właściciela
    spans: Vec<(u32, u32, u32)>,
    first: usize,
    cols: usize,
}

/// white-space: pre-wrap z overflow-wrap: anywhere: łamie po ostatniej spacji, a słowo dłuższe od linii w środku.
fn wrap(text: &str, cols: usize, mut line: impl FnMut(usize, usize)) {
    let mut at = 0;
    for row in text.split('\n') {
        let (mut start, mut n, mut space) = (0, 0, None);
        for (i, c) in row.char_indices() {
            if n == cols {
                let cut = space.take().unwrap_or(i);
                line(at + start, at + cut);
                n = row[cut..i].chars().count();
                start = cut;
            }
            n += 1;
            if c == ' ' {
                space = Some(i + 1);
            }
        }
        line(at + start, at + row.trim_end_matches('\r').len().max(start));
        at += row.len() + 1;
    }
}

impl Mono {
    pub fn set<'a>(&mut self, parts: impl Iterator<Item = &'a str>) {
        self.spans.clear();
        let cols = self.cols.max(20);
        for (p, text) in parts.enumerate() {
            wrap(text, cols, |a, b| self.spans.push((p as u32, a as u32, b as u32)));
        }
        self.spans.shrink_to_fit();
    }

    pub fn len(&self) -> usize {
        self.spans.len()
    }

    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    pub fn first(&self) -> usize {
        self.first
    }

    /// Linia u góry widoku, dla której wczytano bieżące okno.
    pub fn top(&self) -> usize {
        if self.first == 0 {
            0
        } else {
            self.first + MARGIN
        }
    }

    /// Lista zmieniła szerokość, więc tekst trzeba połamać od nowa.
    pub fn resized(&mut self, cols: usize) -> bool {
        std::mem::replace(&mut self.cols, cols) != cols
    }

    /// Widok od linii `top` wyszedł poza zapas wczytanych linii.
    pub fn left(&self, top: usize) -> bool {
        (self.first > 0 && top < self.first + 4) || top + WINDOW / 2 > self.first + WINDOW
    }

    /// Linie wokół `top`; `text` oddaje część o danym numerze i jej poziom (kolor).
    pub fn lines<'a>(
        &mut self,
        top: usize,
        text: impl Fn(usize) -> (&'a str, i32),
    ) -> ModelRc<MonoLine> {
        self.first = top.saturating_sub(MARGIN).min(self.spans.len());
        let end = (self.first + WINDOW).min(self.spans.len());
        let rows: Vec<MonoLine> = self.spans[self.first..end]
            .iter()
            .map(|&(p, a, b)| {
                let (text, level) = text(p as usize);
                MonoLine {
                    text: text.get(a as usize..b as usize).unwrap_or("").into(),
                    level,
                }
            })
            .collect();
        ModelRc::new(VecModel::from(rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(text: &str, cols: usize) -> Vec<&str> {
        let mut out = Vec::new();
        wrap(text, cols, |a, b| out.push(&text[a..b]));
        out
    }

    #[test]
    fn long_lines_break_at_spaces_and_inside_words_only_when_they_must() {
        assert_eq!(split("ala ma kota", 7), ["ala ma ", "kota"]);
        assert_eq!(split("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(split("a\r\nżółć ok", 20), ["a", "żółć ok"]);
        assert_eq!(split("żółćżółć", 3), ["żół", "ćżó", "łć"]);
        assert_eq!(split("", 20), [""]);
    }
}
