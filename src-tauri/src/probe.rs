//! symphonia rezerwuje tyle pamięci, ile wpisano w plik, a nieudana rezerwacja zamyka program bez paniki.
//! Dlatego nic w pliku nie może zadeklarować więcej bajtów, niż ma on cały; urwane pobranie przechodzi.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use symphonia::core::errors::{decode_error, Result};
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::probe::{Descriptor, Instantiate, Probe, QueryDescriptor};
use symphonia::default::formats::{FlacReader, IsoMp4Reader, MkvReader};

const TOO_BIG: &str = "a size inside the file is larger than the file";

pub fn get() -> &'static Probe {
    static PROBE: LazyLock<Probe> = LazyLock::new(|| {
        let mut p = Probe::default();
        // wygrywa pierwszy zarejestrowany, więc zwykłe czytniki tych trzech formatów nie dochodzą do głosu
        add::<FlacReader>(&mut p, |s, o| open::<FlacReader>(s, o, 0, flac));
        add::<IsoMp4Reader>(&mut p, |s, o| open::<IsoMp4Reader>(s, o, 4, mp4));
        add::<MkvReader>(&mut p, |s, o| open::<MkvReader>(s, o, 0, mkv));
        symphonia::default::register_enabled_formats(&mut p);
        p
    });
    &PROBE
}

type Open = fn(MediaSourceStream, &FormatOptions) -> Result<Box<dyn FormatReader>>;

fn add<R: QueryDescriptor>(p: &mut Probe, open: Open) {
    for d in R::query() {
        p.register(&Descriptor {
            inst: Instantiate::Format(open),
            ..*d
        });
    }
}

fn open<R: FormatReader + 'static>(
    mut s: MediaSourceStream,
    o: &FormatOptions,
    back: u64,
    fits: fn(&mut MediaSourceStream, u64, u64) -> io::Result<bool>,
) -> Result<Box<dyn FormatReader>> {
    if let (true, Some(len)) = (s.is_seekable(), s.byte_len()) {
        let at = s.stream_position()?;
        let start = at.saturating_sub(back);
        // koniec pliku w połowie nagłówka zgłosi sam czytnik
        let ok = fits(&mut s, start, len).unwrap_or(true);
        s.seek(SeekFrom::Start(start))?;
        // czytnik MP4 cofa się o 4 bajty tylko w tym, co już przeczytano
        skip(&mut s, at - start)?;
        if !ok {
            return decode_error(TOO_BIG);
        }
    }
    Ok(Box::new(R::try_new(s, o)?))
}

fn number<const N: usize>(s: &mut impl Read) -> io::Result<u64> {
    let mut b = [0; N];
    s.read_exact(&mut b)?;
    Ok(b.iter().fold(0, |n, b| n << 8 | u64::from(*b)))
}

fn le32(s: &mut impl Read) -> io::Result<u64> {
    Ok(u64::from((number::<4>(s)? as u32).swap_bytes()))
}

fn skip<S: Read + Seek>(s: &mut S, n: u64) -> io::Result<()> {
    // skok opróżnia bufor strumienia, więc przy krótkich polach szybciej czytać
    if n < 1 << 16 {
        io::copy(&mut s.by_ref().take(n), &mut io::sink())?;
    } else {
        s.seek(SeekFrom::Current(n as i64))?;
    }
    Ok(())
}

fn flac<S: Read + Seek>(s: &mut S, start: u64, len: u64) -> io::Result<bool> {
    let mut at = start + 4;
    loop {
        s.seek(SeekFrom::Start(at))?;
        let head = number::<4>(s)?;
        at += 4 + (head & 0xff_ffff);
        let ok = match head >> 24 & 0x7f {
            4 => comments(s, at, len)?,
            6 => picture(s, len)?,
            _ => true,
        };
        if !ok || head >> 31 == 1 {
            return Ok(ok);
        }
    }
}

fn comments<S: Read + Seek>(s: &mut S, end: u64, len: u64) -> io::Result<bool> {
    let vendor = le32(s)?;
    skip(s, vendor)?;
    for _ in 0..le32(s)? {
        let n = le32(s)?;
        if n > len {
            return Ok(false);
        }
        skip(s, n)?;
        if s.stream_position()? >= end {
            break;
        }
    }
    Ok(true)
}

fn picture<S: Read + Seek>(s: &mut S, len: u64) -> io::Result<bool> {
    skip(s, 4)?;
    // rodzaj pliku i opis, a po opisie cztery liczby o wymiarach
    for more in [0, 16] {
        let n = number::<4>(s)?;
        if n > len {
            return Ok(false);
        }
        skip(s, n + more)?;
    }
    Ok(number::<4>(s)? <= len)
}

fn mp4<S: Read + Seek>(s: &mut S, start: u64, len: u64) -> io::Result<bool> {
    boxes(s, start, len, len, 0, false)
}

fn boxes<S: Read + Seek>(
    s: &mut S,
    mut at: u64,
    end: u64,
    len: u64,
    depth: u32,
    tags: bool,
) -> io::Result<bool> {
    // najgłębsze prawdziwe drzewo ma 6 poziomów, a bez granicy spreparowany plik przepełniłby stos
    if depth > 8 {
        return Ok(false);
    }
    while at < end {
        s.seek(SeekFrom::Start(at))?;
        let (mut size, mut head) = (number::<4>(s)?, 8);
        let kind = number::<4>(s)? as u32;
        if size == 1 {
            (size, head) = (number::<8>(s)?, 16);
        }
        let next = match size {
            0 => end,
            n => at.saturating_add(n),
        };
        let data = size.saturating_sub(head);
        let ok = match &kind.to_be_bytes() {
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" | b"udta" => {
                boxes(s, at + head, next, len, depth + 1, false)?
            }
            b"meta" => boxes(s, at + head + 4, next, len, depth + 1, false)?,
            b"ilst" => boxes(s, at + head, next, len, depth + 1, true)?,
            b"hdlr" | b"data" | b"mean" | b"name" => data <= len,
            b"stco" => table(s, 4, len)?,
            b"co64" | b"stts" => table(s, 8, len)?,
            b"stsc" => table(s, 12, len)?,
            b"moof" | b"traf" => boxes(s, at + head, next, len, depth + 1, false)?,
            b"trun" => run(s, len)?,
            // jeden wspólny rozmiar próbki nie ma tabeli
            b"stsz" => match number::<8>(s)? as u32 {
                0 => {
                    let n = number::<4>(s)?;
                    n * 4 <= len && sizes(s, n, (0, 0), len)?
                }
                one => u64::from(one) <= len,
            },
            _ if tags => boxes(s, at + head, next, len, depth + 1, false)?,
            _ => true,
        };
        if !ok || next < at + head {
            return Ok(ok);
        }
        at = next;
    }
    Ok(true)
}

fn table(s: &mut impl Read, entry: u64, len: u64) -> io::Result<bool> {
    Ok((number::<8>(s)? & 0xffff_ffff) * entry <= len)
}

/// Czy żadna z `n` próbek nie jest większa niż plik; `around` to pola po 4 bajty przed rozmiarem i za nim.
fn sizes(s: &mut impl Read, n: u64, around: (u64, u64), len: u64) -> io::Result<bool> {
    for _ in 0..n {
        for _ in 0..around.0 {
            number::<4>(s)?;
        }
        if number::<4>(s)? > len {
            return Ok(false);
        }
        for _ in 0..around.1 {
            number::<4>(s)?;
        }
    }
    Ok(true)
}

/// Próbki jednego kawałka MP4 dzielonego na części; które pola ma każda z nich, mówią flagi.
fn run(s: &mut impl Read, len: u64) -> io::Result<bool> {
    let flags = number::<4>(s)?;
    let n = number::<4>(s)?;
    let has = |bit: u64| u64::from(flags & bit != 0);
    for _ in 0..has(1) + has(4) {
        number::<4>(s)?;
    }
    match has(0x200) {
        1 => sizes(s, n, (has(0x100), has(0x400) + has(0x800)), len),
        _ => Ok(true),
    }
}

const SEGMENT: u64 = 0x1853_8067;
const CLUSTER: u64 = 0x1F43_B675;
const TOP: [u64; 7] = [
    SEGMENT,
    CLUSTER,
    0x114D_9B74,
    0x1549_A966,
    0x1654_AE6B,
    0x1C53_BB6B,
    0x1254_C367,
];
// Seek, TrackEntry, Audio, CuePoint, CueTrackPositions, Tag, Targets, SimpleTag, nagłówek EBML i BlockGroup
const INNER: [u64; 10] = [
    0x4DBB,
    0xAE,
    0xE1,
    0xBB,
    0xB7,
    0x7373,
    0x63C0,
    0x67C8,
    0x1A45_DFA3,
    0xA0,
];

fn mkv<S: Read + Seek>(s: &mut S, start: u64, len: u64) -> io::Result<bool> {
    let (mut from, mut segment, mut i) = (vec![start], 0, 0);
    while i < from.len() {
        s.seek(SeekFrom::Start(from[i]))?;
        // spis wskazuje też części za muzyką; koniec pliku w jednej nie zwalnia z czytania następnych
        if let Ok(false) = elements(s, len, &mut segment, &mut from) {
            return Ok(false);
        }
        i += 1;
    }
    Ok(true)
}

/// Id i rozmiar elementu od bieżącego miejsca; rozmiar 0xff oznacza element do końca pliku.
fn element(s: &mut impl Read, lost: bool) -> io::Result<(u64, u64)> {
    let mut id = if lost { 0 } else { number::<1>(s)? };
    if id < 0x10 {
        // tak samo jak czytnik: po śmieciach szuka najbliższej dużej części
        while !TOP.contains(&id) {
            id = (id << 8 | number::<1>(s)?) & 0xffff_ffff;
        }
    } else {
        for _ in 0..(id as u8).leading_zeros() {
            id = id << 8 | number::<1>(s)?;
        }
    }
    let size = match number::<1>(s)? {
        0xff => 0,
        first => vint(s, first)?,
    };
    Ok((id, size))
}

fn vint(s: &mut impl Read, first: u64) -> io::Result<u64> {
    let more = (first as u8).leading_zeros();
    let mut n = first & (0x7f >> more);
    for _ in 0..more {
        n = n << 8 | number::<1>(s)?;
    }
    Ok(n)
}

fn elements<S: Read + Seek>(
    s: &mut S,
    len: u64,
    segment: &mut u64,
    from: &mut Vec<u64>,
) -> io::Result<bool> {
    loop {
        let (id, size) = element(s, false)?;
        match id {
            CLUSTER => return Ok(true),
            SEGMENT => *segment = s.stream_position()?,
            _ if TOP.contains(&id) || INNER.contains(&id) => {}
            _ if size > len => return Ok(false),
            // SeekPosition liczy się od początku segmentu
            0x53AC if size <= 8 => {
                let mut at = 0;
                for _ in 0..size {
                    at = at << 8 | number::<1>(s)?;
                }
                if at < len && from.len() < 16 {
                    from.push(*segment + at);
                }
            }
            _ => skip(s, size)?,
        }
    }
}

/// MP4 z kawałków z opisem na początku, jaki wysyła YouTube.
fn in_pieces<S: Read + Seek>(s: &mut S) -> io::Result<bool> {
    let (mut at, mut described) = (0, false);
    loop {
        s.seek(SeekFrom::Start(at))?;
        let size = number::<4>(s)?;
        match &(number::<4>(s)? as u32).to_be_bytes() {
            b"ftyp" => {}
            _ if at == 0 || size < 8 => return Ok(false),
            b"sidx" | b"moof" => return Ok(described),
            b"mdat" => return Ok(false),
            b"moov" => described = true,
            _ => {}
        }
        at += size.max(8);
    }
}

/// Plik podawany czytnikowi w trakcie grania. Klastrów WebM nie da się sprawdzić przed startem, bo utwór dopiero
/// się pobiera, więc rozmiary w nich sprawdza każdy odczyt.
pub struct Checked<R> {
    inner: R,
    pos: u64,
    len: u64,
    webm: bool,
    /// Początek następnego nieprzejrzanego elementu.
    next: u64,
    /// Początek zawartości ostatniego przejrzanego: skok w jej środek nie trafia na początek elementu.
    data: u64,
    /// Między elementami są śmieci i `next` stoi w środku nich.
    lost: bool,
    pieces: bool,
    /// Czytnik MP4 przy otwarciu przechodzi cały plik, o ile umie w nim skakać; do tej chwili udajemy, że nie umie,
    /// bo inaczej pierwszy dźwięk czekałby na pobranie całego utworu.
    pub opened: Arc<AtomicBool>,
}

impl<R: Read + Seek> Checked<R> {
    pub fn new(mut inner: R, len: Option<u64>) -> Self {
        let webm = number::<4>(&mut inner).is_ok_and(|m| m == 0x1A45_DFA3);
        // bez odczytu od zera nie ma czego sprawdzać, a błąd i tak wróci przy pierwszym czytaniu
        let _ = inner.seek(SeekFrom::Start(0));
        let pieces = !webm && in_pieces(&mut inner).unwrap_or(false);
        let _ = inner.seek(SeekFrom::Start(0));
        Checked {
            inner,
            pos: 0,
            // serwer nie podał rozmiaru: żaden pakiet dźwięku nie zbliża się do 64 MB
            len: len.unwrap_or(64 << 20),
            webm,
            next: 0,
            data: 0,
            lost: false,
            pieces,
            opened: Arc::default(),
        }
    }

    /// Ile bajtów od `pos` jest sprawdzonych; każde pudełko MP4 sprawdza, zanim czytnik dostanie jego początek.
    fn room(&mut self) -> io::Result<u64> {
        while self.next <= self.pos {
            let at = self.next;
            self.inner.seek(SeekFrom::Start(at))?;
            let Some(size) = whole(number::<4>(&mut self.inner))? else {
                return Ok(u64::MAX);
            };
            let next = match size {
                0 => self.len.max(at + 8),
                1 => match whole(number::<12>(&mut self.inner))? {
                    Some(long) => at.saturating_add(long),
                    None => return Ok(u64::MAX),
                },
                n => at + n,
            };
            let ok = whole(boxes(&mut self.inner, at, next, self.len, 0, false))?;
            if next < at + 8 || ok == Some(false) {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, TOO_BIG));
            }
            self.next = next;
        }
        Ok(self.next - self.pos)
    }

    /// Ile z `got` jest w porządku; zły element na samym początku to błąd.
    fn check(&mut self, got: &mut [u8]) -> io::Result<usize> {
        let end = self.pos + got.len() as u64;
        while self.next < end {
            self.inner.seek(SeekFrom::Start(self.next))?;
            // nagłówek urwany na końcu porcji wróci tu przy następnym odczycie; czekanie na resztę zatrzymałoby grę
            let mut head = self.inner.by_ref().take(end - self.next);
            let Some((id, size)) = whole(element(&mut head, self.lost))? else {
                // w śmieciach szuka dalej od tego miejsca; od początku przy każdym odczycie trwałoby minuty
                if end - self.next > 12 {
                    (self.next, self.lost) = (end - 3, true);
                }
                break;
            };
            self.lost = false;
            let data = self.inner.stream_position()?;
            if TOP.contains(&id) || INNER.contains(&id) {
                (self.next, self.data) = (data, data);
                continue;
            }
            if size > self.len {
                return match self.next.saturating_sub(self.pos) {
                    0 => Err(io::Error::new(io::ErrorKind::UnexpectedEof, TOO_BIG)),
                    good => Ok(good as usize),
                };
            }
            if let 0xA1 | 0xA3 = id {
                let Some(bad) = whole(bad_lacing(&mut self.inner, data, size, end))? else {
                    break;
                };
                if let Some(at) = bad {
                    // cały blok jako jedna ramka: dekoder ją odrzuci i zagra następną
                    if let Some(b) = at
                        .checked_sub(self.pos)
                        .and_then(|i| got.get_mut(i as usize))
                    {
                        *b &= !6;
                    }
                }
            }
            (self.next, self.data) = (data + size, data);
        }
        Ok(got.len())
    }
}

/// None, gdy skończyły się bajty; przerwane czekanie na sieć wraca do dekodera, bo czeka tam przewinięcie.
fn whole<T>(got: io::Result<T>) -> io::Result<Option<T>> {
    match got {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        got => got.map(Some),
    }
}

/// Miejsce flag bloku, w którym rozmiary ramek (EBML lacing) nie mieszczą się w nim samym.
/// Flagi muszą leżeć przed `end`, bo dalej jeszcze ich nie oddaliśmy; rozmiary ramek mogą być dalej.
fn bad_lacing<S: Read + Seek>(
    s: &mut S,
    data: u64,
    size: u64,
    end: u64,
) -> io::Result<Option<u64>> {
    let mut head = s.by_ref().take(end.saturating_sub(data));
    let track = number::<1>(&mut head)?;
    vint(&mut head, track)?;
    number::<2>(&mut head)?;
    let flags = number::<1>(&mut head)?;
    if flags & 6 != 6 {
        return Ok(None);
    }
    let at = s.stream_position()? - 1;
    let (mut one, mut all) = (0i64, 0i64);
    for i in 0..number::<1>(s)? {
        let first = number::<1>(s)?;
        let n = vint(s, first)? as i64;
        // następne rozmiary to różnice przesunięte o połowę zakresu, jaki mieści się w tylu bajtach
        one = match i {
            0 => n,
            _ => one + n - ((1i64 << (7 * ((first as u8).leading_zeros() + 1).min(8) - 1)) - 1),
        };
        all += one;
        // 0xff czytnik bierze za rozmiar nieznany, czyli największy możliwy
        if matches!(first, 0 | 0xff) || one < 0 || all > size as i64 {
            return Ok(Some(at));
        }
    }
    let head = s.stream_position()? - data;
    Ok((all as u64 + head > size).then_some(at))
}

/// AAC z nagłówkiem MPEG-2 (FFF9) symphonia pomija, a od znanego jej FFF1 różni się on jednym bitem.
pub struct Adts<R> {
    inner: R,
    on: bool,
    /// Bajt nagłówka, który przyjdzie następny, i ile bajtów klatki zostało do kolejnego.
    at: u8,
    left: usize,
}

impl<R> Adts<R> {
    pub fn new(inner: R, on: bool) -> Self {
        Adts {
            inner,
            on,
            at: 0,
            left: 0,
        }
    }

    fn mend(&mut self, b: &mut u8) {
        if self.left > 0 && self.at == 0 {
            self.left -= 1;
            return;
        }
        self.at = match (self.at, *b) {
            (0, 0xff) | (1, 0xff) => 1,
            (1, 0xf1 | 0xf9) => {
                *b = 0xf1;
                2
            }
            (2, _) => 3,
            (3, n) => {
                self.left = ((n & 3) as usize) << 11;
                4
            }
            (4, n) => {
                self.left |= (n as usize) << 3;
                5
            }
            (5, n) => {
                let left = (self.left | (n >> 5) as usize).saturating_sub(6);
                // klatka stereo ma najwyżej 1536 bajtów, więc dłuższa to przypadkowe bajty w środku danych
                self.left = if left > 2048 { 0 } else { left };
                0
            }
            _ => 0,
        };
    }
}

impl<R: Read> Read for Adts<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(out)?;
        if self.on {
            out[..n].iter_mut().for_each(|b| self.mend(b));
        }
        Ok(n)
    }
}

impl<R: Seek> Seek for Adts<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        (self.at, self.left) = (0, 0);
        self.inner.seek(to)
    }
}

impl<R: MediaSource> MediaSource for Adts<R> {
    fn is_seekable(&self) -> bool {
        self.inner.is_seekable()
    }

    fn byte_len(&self) -> Option<u64> {
        self.inner.byte_len()
    }
}

impl<R: Read + Seek> Read for Checked<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let mut room = out.len();
        if self.pieces {
            let free = self.room();
            self.inner.seek(SeekFrom::Start(self.pos))?;
            room = free?.min(room as u64) as usize;
        }
        let mut n = self.inner.read(&mut out[..room])?;
        if self.webm {
            let good = self.check(&mut out[..n]);
            n = *good.as_ref().unwrap_or(&0);
            self.inner.seek(SeekFrom::Start(self.pos + n as u64))?;
            good?;
        }
        self.pos += n as u64;
        Ok(n)
    }
}

impl<R: Read + Seek> Seek for Checked<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.pos = self.inner.seek(to)?;
        if self.webm && !(self.data..self.next).contains(&self.pos) {
            (self.next, self.data, self.lost) = (self.pos, self.pos, false);
        }
        Ok(self.pos)
    }
}

impl<R: MediaSource> MediaSource for Checked<R> {
    fn is_seekable(&self) -> bool {
        self.inner.is_seekable() && (!self.pieces || self.opened.load(Ordering::Relaxed))
    }

    fn byte_len(&self) -> Option<u64> {
        self.inner.byte_len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use symphonia::core::errors::Error;

    fn refused(b: Vec<u8>) -> bool {
        let s = MediaSourceStream::new(Box::new(io::Cursor::new(b)), Default::default());
        let got = get().format(
            &Default::default(),
            s,
            &Default::default(),
            &Default::default(),
        );
        matches!(got, Err(Error::DecodeError(TOO_BIG)))
    }

    #[test]
    fn a_flac_text_or_picture_larger_than_the_file_is_refused() {
        let file = |kind: u8, body: &[u32]| {
            let body: Vec<u8> = body.iter().flat_map(|n| n.to_be_bytes()).collect();
            let head = 0x8000_0000 | u32::from(kind) << 24 | body.len() as u32;
            let mut b = b"fLaC\0\0\0\x22".to_vec();
            b.extend([0; 34]);
            b.extend(head.to_be_bytes());
            b.extend(body);
            b
        };
        let one = 1u32.swap_bytes();
        assert!(refused(file(4, &[0, one, 0xffff_ff7f])));
        assert!(!refused(file(4, &[0, one, 0])));
        assert!(refused(file(6, &[3, 0x7fff_ffff])));
        assert!(refused(file(6, &[3, 0, 0, 0, 0, 0, 0, 0x7fff_ffff])));
        assert!(!refused(file(6, &[3, 0, 0, 0, 0, 0, 0, 0])));
    }

    #[test]
    fn an_mp4_table_or_text_larger_than_the_file_is_refused() {
        let wrap = |path: &[&[u8; 4]], inner: Vec<u8>| {
            path.iter().rev().fold(inner, |b, kind| {
                let extra: &[u8] = if *kind == b"meta" { &[0; 4] } else { &[] };
                let size = (8 + extra.len() + b.len()) as u32;
                [&size.to_be_bytes()[..], &kind[..], extra, &b].concat()
            })
        };
        let file = |inner| {
            let mut b = wrap(&[b"ftyp"], b"M4A \0\0\0\0".to_vec());
            b.extend(inner);
            b
        };
        let table = |kind: &'static [u8; 4], n: u32| {
            let zeros = if kind == b"stsz" { 8 } else { 4 };
            let b = [&vec![0; zeros][..], &n.to_be_bytes()].concat();
            file(wrap(
                &[b"moov", b"trak", b"mdia", b"minf", b"stbl", kind],
                b,
            ))
        };
        for kind in [b"stsz", b"stco", b"co64", b"stsc", b"stts"] {
            assert!(refused(table(kind, u32::MAX)));
            assert!(!refused(table(kind, 1)));
        }
        let long = [&[0, 0, 0, 1][..], b"data", &(1u64 << 50).to_be_bytes()].concat();
        let title = [b"moov", b"udta", b"meta", b"ilst", b"\xa9nam"];
        assert!(refused(file(wrap(&title, long))));
        let deep = wrap(&[b"moov"; 5000], Vec::new());
        assert!(refused(file(deep)));
    }

    #[test]
    fn a_webm_element_larger_than_the_file_is_refused_also_behind_the_music() {
        let el =
            |id: &[u8], b: &[u8], size: u64| [id, &(size | 1 << 56).to_be_bytes()[..], b].concat();
        let all = |id: &[u8], b: &[u8]| el(id, b, b.len() as u64);
        let huge = all(
            b"\x16\x54\xAE\x6B",
            &all(b"\xAE", &el(b"\x63\xA2", b"OpusHead", 1 << 50)),
        );
        let ebml = all(b"\x1A\x45\xDF\xA3", &all(b"\x42\x82", b"webm"));
        let file = |b: &[u8]| [&ebml[..], &all(b"\x18\x53\x80\x67", b)].concat();
        assert!(refused(file(&huge)));

        let cluster = all(b"\x1F\x43\xB6\x75", &[0; 40]);
        assert!(!refused(file(&[&cluster[..], &huge].concat())));
        let index = |at: u64| {
            all(
                b"\x11\x4D\x9B\x74",
                &all(b"\x4D\xBB", &all(b"\x53\xAC", &at.to_be_bytes())),
            )
        };
        let at = index(0).len() + cluster.len();
        let b = [&index(at as u64)[..], &cluster, &huge].concat();
        assert!(refused(file(&b)));
    }

    fn packets(b: Vec<u8>, len: Option<u64>) -> usize {
        let len = len.or(Some(b.len() as u64)).filter(|l| *l > 0);
        let s = Checked::new(io::Cursor::new(b), len);
        let s = MediaSourceStream::new(Box::new(s), Default::default());
        let hint = Default::default();
        let got = get().format(&hint, s, &Default::default(), &Default::default());
        let mut f = got.unwrap().format;
        let mut n = 0;
        while f.next_packet().is_ok() {
            n += 1;
        }
        n
    }

    /// Początek piątego bloku pliku i miejsce, od którego zaczyna się jego zawartość.
    fn block(b: &[u8]) -> (usize, usize) {
        let mut s = io::Cursor::new(b);
        let cluster = b.windows(4).position(|w| w == b"\x1F\x43\xB6\x75");
        s.set_position(cluster.unwrap() as u64);
        let mut seen = 0;
        loop {
            let from = s.position() as usize;
            let (id, size) = element(&mut s, false).unwrap();
            seen += usize::from(id == 0xA3);
            if seen == 5 {
                return (from, s.position() as usize);
            }
            if id != CLUSTER {
                skip(&mut s, size).unwrap();
            }
        }
    }

    #[test]
    fn a_damaged_block_in_the_middle_of_a_webm_does_not_close_the_program() {
        let song = include_bytes!("../tests/fixtures/tone.webm").to_vec();
        let all = packets(song.clone(), None);
        assert!(all > 100, "{all}");
        let (from, data) = block(&song);

        // flagi mówią o ramkach EBML, a pierwsza miałaby wiele petabajtów
        let mut b = song.clone();
        b[data + 3] |= 6;
        b[data + 4..data + 13].copy_from_slice(&[1, 1, 0xff, 0, 0, 0, 0, 0, 0]);
        assert_eq!(packets(b, None), all, "the other blocks are read");

        // blok większy niż plik w grupie o nieznanym rozmiarze, z podaną długością pliku i bez niej
        let mut b = song.clone();
        let huge = [0xA0, 0xff, 0xA1, 1, 0xff, 0, 0, 0, 0, 0, 0];
        b[from..from + huge.len()].copy_from_slice(&huge);
        assert_eq!(packets(b.clone(), None), 4);
        assert_eq!(packets(b, Some(0)), 4);
    }

    /// Zapamiętuje najdalszy przeczytany bajt.
    struct Far(io::Cursor<Vec<u8>>, Arc<std::sync::atomic::AtomicU64>);

    impl Read for Far {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let n = self.0.read(out)?;
            self.1.fetch_max(self.0.position(), Ordering::Relaxed);
            Ok(n)
        }
    }

    impl Seek for Far {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.0.seek(to)
        }
    }

    impl MediaSource for Far {
        fn is_seekable(&self) -> bool {
            true
        }

        fn byte_len(&self) -> Option<u64> {
            Some(self.0.get_ref().len() as u64)
        }
    }

    #[test]
    fn an_mp4_in_pieces_opens_from_the_first_one_and_the_rest_is_checked_on_the_way() {
        let song = include_bytes!("../tests/fixtures/pieces.m4a").to_vec();
        let moofs: Vec<_> = (0..song.len() - 4)
            .filter(|i| &song[*i..i + 4] == b"moof")
            .collect();
        let read = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let s = Checked::new(
            Far(io::Cursor::new(song.clone()), read.clone()),
            Some(song.len() as u64),
        );
        let opened = s.opened.clone();
        let s = MediaSourceStream::new(Box::new(s), Default::default());
        let hint = Default::default();
        let got = get().format(&hint, s, &Default::default(), &Default::default());
        let mut f = got.unwrap().format;
        opened.store(true, Ordering::Relaxed);
        f.next_packet().unwrap();
        let far = read.load(Ordering::Relaxed) as usize;
        assert!(far < moofs[2], "{far} {moofs:?}");

        let mut ts = vec![0];
        ts.extend(std::iter::from_fn(|| f.next_packet().ok()).map(|p| p.ts()));
        let to = |ts| symphonia::core::formats::SeekTo::TimeStamp { ts, track_id: 0 };
        for want in [ts[ts.len() - 2], ts[1]] {
            f.seek(symphonia::core::formats::SeekMode::Accurate, to(want))
                .unwrap();
            assert_eq!(f.next_packet().unwrap().ts(), want);
        }
        assert_eq!(packets(song.clone(), None), ts.len());

        // druga próbka czwartego kawałka większa niż plik: kawałek odpada w całości, zanim czytnik go zobaczy
        let run = |at: usize| at + song[at..].windows(4).position(|w| w == b"trun").unwrap();
        let count = |at: usize| u32::from_be_bytes(song[run(at) + 8..][..4].try_into().unwrap());
        let before: u32 = moofs[..3].iter().map(|at| count(*at)).sum();
        let mut b = song.clone();
        b[run(moofs[3]) + 20..][..4].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(packets(b, None), before as usize);
    }

    #[test]
    fn frames_packed_into_one_block_are_left_alone_when_they_fit() {
        // ścieżka 1, czas 0, trzy ramki po 4, 4 i 3 bajty
        let block = |first: u8, data: usize| {
            let mut b = vec![0x81, 0, 0, 0x86, 2, first, 0xBF];
            b.resize(b.len() + data, 0);
            let len = b.len() as u64;
            bad_lacing(&mut io::Cursor::new(&b), 0, len, len).unwrap()
        };
        assert_eq!(block(0x84, 11), None);
        assert_eq!(block(0x84, 7), Some(3));
        assert_eq!(block(0xff, 11), Some(3));
    }

    #[test]
    fn mpeg_2_headers_turn_into_the_ones_symphonia_knows() {
        // trzy klatki po 7 bajtów nagłówka i 6 danych; w danych jest coś, co tylko wygląda na nagłówek
        let frame = |second: u8| {
            [
                0xff, second, 0x50, 0x80, 1, 0xbf, 0xfc, 0xff, 0xf9, 1, 2, 3, 4,
            ]
        };
        let all = |second| [frame(second), frame(second), frame(second)].concat();
        for start in [0, 9] {
            let mut out = Vec::new();
            // strumień radia zaczyna się w środku klatki
            let mut r = Adts::new(io::Cursor::new(all(0xf9)[13 - start..].to_vec()), true);
            r.read_to_end(&mut out).unwrap();
            assert_eq!(out[start..], all(0xf1)[13..], "{start}");
            assert_eq!(out.len(), start + 26);
        }
        let mut same = Vec::new();
        Adts::new(io::Cursor::new(all(0xf9)), false)
            .read_to_end(&mut same)
            .unwrap();
        assert_eq!(same, all(0xf9));
    }

    #[test]
    fn whole_and_cut_songs_are_never_refused() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
        for f in std::fs::read_dir(dir).unwrap().flatten() {
            let b = std::fs::read(f.path()).unwrap();
            for part in [b.len(), b.len() * 9 / 10, b.len() / 2] {
                // na urwanym WebM symphonia panikuje, co aplikacja łapie przy każdym odczycie
                let bad = std::panic::catch_unwind(|| refused(b[..part].to_vec()));
                assert!(!bad.unwrap_or(false), "{:?} {part}", f.path());
            }
        }
    }
}
