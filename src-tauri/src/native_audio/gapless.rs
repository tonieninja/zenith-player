//! Dopełnienie kodeka na początku i końcu pliku, którego symphonia nie wycina: edit list w mp4 i DiscardPadding w webm.
use std::io::{Read, Seek, SeekFrom};

/// Nagranie bez dopełnienia, w sekundach czasu pliku.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Edit {
    pub lead: f64,
    /// None przy pliku z fragmentów, który nie zna swojej długości.
    pub len: Option<f64>,
}

struct Area {
    at: u64,
    end: u64,
}

fn be(b: &[u8]) -> u64 {
    b.iter().fold(0, |v, x| v << 8 | u64::from(*x))
}

/// Pudełko mp4 wewnątrz `a`; czyta same nagłówki, bo moov długiego pliku ma kilka MB.
fn boxes<R: Read + Seek>(r: &mut R, a: &Area, kind: &[u8; 4]) -> Vec<Area> {
    let (mut at, mut found) = (a.at, Vec::new());
    while at + 8 <= a.end {
        let mut h = [0u8; 16];
        if r.seek(SeekFrom::Start(at)).is_err() || r.read_exact(&mut h[..8]).is_err() {
            break;
        }
        let (mut size, mut head) = (be(&h[..4]), 8);
        if size == 1 {
            if r.read_exact(&mut h[8..]).is_err() {
                break;
            }
            (size, head) = (be(&h[8..]), 16);
        }
        let end = if size == 0 {
            a.end
        } else {
            at.saturating_add(size)
        };
        if end < at + head || end > a.end {
            break;
        }
        if &h[4..8] == kind {
            found.push(Area { at: at + head, end });
            // jedyny powtarzany poziom to ścieżki; za resztą nie ma po co iść przez cały plik
            if kind != b"trak" {
                break;
            }
        }
        at = end;
    }
    found
}

fn bytes<R: Read + Seek>(r: &mut R, a: &Area, max: u64) -> Option<Vec<u8>> {
    let mut b = vec![0; (a.end - a.at).min(max) as usize];
    r.seek(SeekFrom::Start(a.at)).ok()?;
    r.read_exact(&mut b).ok()?;
    Some(b)
}

// timescale stoi za czasami utworzenia i zmiany, które w wersji 1 mają po 8 bajtów
fn timescale(b: &[u8]) -> Option<f64> {
    let at = if *b.first()? == 1 { 20 } else { 12 };
    Some(be(b.get(at..at + 4)?) as f64).filter(|t| *t > 0.0)
}

pub fn mp4_edit<R: Read + Seek>(r: &mut R, len: u64) -> Option<Edit> {
    let whole = Area { at: 0, end: len };
    let moov = boxes(r, &whole, b"moov").pop()?;
    let mvhd = boxes(r, &moov, b"mvhd").pop()?;
    let movie = timescale(&bytes(r, &mvhd, 32)?)?;
    for trak in boxes(r, &moov, b"trak") {
        let Some(mdia) = boxes(r, &trak, b"mdia").pop() else {
            continue;
        };
        let Some(hdlr) = boxes(r, &mdia, b"hdlr").pop() else {
            continue;
        };
        if bytes(r, &hdlr, 12)?.get(8..12) != Some(b"soun") {
            continue;
        }
        let mdhd = boxes(r, &mdia, b"mdhd").pop()?;
        let media = timescale(&bytes(r, &mdhd, 32)?)?;
        let edts = boxes(r, &trak, b"edts").pop()?;
        let elst = boxes(r, &edts, b"elst").pop()?;
        return edit(&bytes(r, &elst, 4096)?, movie, media);
    }
    None
}

fn edit(b: &[u8], movie: f64, media: f64) -> Option<Edit> {
    let w = if *b.first()? == 1 { 8 } else { 4 };
    let n = be(b.get(4..8)?) as usize;
    let sign = if w == 8 {
        u64::MAX
    } else {
        u64::from(u32::MAX)
    };
    let mut real = b
        .get(8..)?
        .chunks_exact(2 * w + 4)
        .take(n)
        .map(|e| (be(&e[..w]), be(&e[w..2 * w])));
    // wpis z czasem -1 to pusta przerwa przed nagraniem
    let (len, at) = real.find(|(_, at)| *at != sign)?;
    // dwa odcinki nagrania to montaż, a nie samo dopełnienie
    if real.any(|(_, at)| at != sign) {
        return None;
    }
    let lead = at as f64 / media;
    (lead < 0.5).then(|| Edit {
        lead,
        len: Some(len as f64 / movie).filter(|l| *l > 0.0),
    })
}

/// Sekundy dopełnienia z ostatniego bloku webm; `tail` to końcówka pliku.
pub fn webm_padding(tail: &[u8]) -> f64 {
    let at = |i: usize| -> Option<f64> {
        let w = (*tail.get(i + 2)? ^ 0x80) as usize;
        let v = tail
            .get(i + 3..i + 3 + w)
            .filter(|_| (1..=8).contains(&w))?;
        // najdłuższa ramka Opus ma 120 ms, więc większa liczba to przypadkowe bajty
        Some(be(v) as f64 / 1e9).filter(|s| *s > 0.0 && *s <= 0.12)
    };
    let hits = (0..tail.len())
        .rev()
        .filter(|&i| tail[i..].starts_with(&[0x75, 0xa2]));
    hits.filter_map(at).next().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
    }

    fn head(scale: u32) -> Vec<u8> {
        [&[0; 12][..], &scale.to_be_bytes(), &[0; 8]].concat()
    }

    fn elst(rows: &[(u32, i32)]) -> Vec<u8> {
        let mut b = [&[0; 4][..], &(rows.len() as u32).to_be_bytes()].concat();
        for (len, at) in rows {
            b.extend([len.to_be_bytes(), at.to_be_bytes(), [0, 1, 0, 0]].concat());
        }
        b
    }

    fn file(rows: &[(u32, i32)]) -> Vec<u8> {
        let trak = |kind: &[u8; 4], e: &[u8]| {
            let hdlr = bx(b"hdlr", &[&[0; 8][..], kind, &[0; 12]].concat());
            let mdia = bx(b"mdia", &[bx(b"mdhd", &head(44_100)), hdlr].concat());
            bx(b"trak", &[bx(b"edts", &bx(b"elst", e)), mdia].concat())
        };
        let text = trak(b"text", &elst(&[(9, 9)]));
        let moov = [bx(b"mvhd", &head(1000)), text, trak(b"soun", &elst(rows))].concat();
        [
            bx(b"ftyp", b"M4A "),
            bx(b"mdat", &[1; 50]),
            bx(b"moov", &moov),
        ]
        .concat()
    }

    #[test]
    fn the_edit_list_of_the_audio_track_gives_the_real_start_and_length() {
        let read = |rows: &[(u32, i32)]| {
            let f = file(rows);
            mp4_edit(&mut Cursor::new(&f), f.len() as u64)
        };
        let e = read(&[(3000, 1024)]).unwrap();
        assert!((e.lead - 1024.0 / 44_100.0).abs() < 1e-9 && e.len == Some(3.0));
        assert_eq!(read(&[(100, -1), (0, 2112)]).unwrap().len, None);
        assert_eq!(read(&[(1000, 0), (1000, 88_200)]), None);
        assert_eq!(mp4_edit(&mut Cursor::new(b"not an mp4 at all"), 17), None);
    }

    #[test]
    fn the_last_discard_padding_wins_over_stray_bytes() {
        let ns = 13_500_000u32.to_be_bytes();
        let tail = [
            &[0x75, 0xa2, 0x84, 0xff, 0, 0, 0, 1][..],
            &[0x75, 0xa2, 0x84],
            &ns,
            &[7; 9],
        ]
        .concat();
        assert!((webm_padding(&tail) - 0.0135).abs() < 1e-9);
        assert_eq!(webm_padding(&[0x75, 0xa2]), 0.0);
    }
}
