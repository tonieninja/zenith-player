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
        let ok = fits(&mut s, start, len).unwrap_or(true);
        s.seek(SeekFrom::Start(start))?;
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
        if let Ok(false) = elements(s, len, &mut segment, &mut from) {
            return Ok(false);
        }
        i += 1;
    }
    Ok(true)
}

fn element(s: &mut impl Read, lost: bool) -> io::Result<(u64, u64)> {
    let mut id = if lost { 0 } else { number::<1>(s)? };
    if id < 0x10 {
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

pub struct Checked<R> {
    inner: R,
    pos: u64,
    len: u64,
    webm: bool,
    next: u64,
    data: u64,
    lost: bool,
    pieces: bool,
    pub opened: Arc<AtomicBool>,
}

struct Near<'a, R> {
    got: &'a [u8],
    from: u64,
    at: u64,
    inner: &'a mut R,
}

impl<R: Read + Seek> Read for Near<'_, R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let near = self.at.checked_sub(self.from);
        let near = near.and_then(|i| self.got.get(i as usize..));
        let n = match near.filter(|left| !left.is_empty()) {
            Some(mut left) => left.read(out)?,
            None => {
                self.inner.seek(SeekFrom::Start(self.at))?;
                self.inner.read(out)?
            }
        };
        self.at += n as u64;
        Ok(n)
    }
}

impl<R: Read + Seek> Checked<R> {
    pub fn new(mut inner: R, len: Option<u64>) -> Self {
        let webm = number::<4>(&mut inner).is_ok_and(|m| m == 0x1A45_DFA3);
        let _ = inner.seek(SeekFrom::Start(0));
        let pieces = !webm && in_pieces(&mut inner).unwrap_or(false);
        let _ = inner.seek(SeekFrom::Start(0));
        Checked {
            inner,
            pos: 0,
            len: len.unwrap_or(64 << 20),
            webm,
            next: 0,
            data: 0,
            lost: false,
            pieces,
            opened: Arc::default(),
        }
    }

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

    fn check(&mut self, got: &mut [u8]) -> io::Result<usize> {
        let end = self.pos + got.len() as u64;
        while self.next < end {
            let mut near = Near {
                got: &*got,
                from: self.pos,
                at: self.next,
                inner: &mut self.inner,
            };
            let mut head = near.by_ref().take(end - self.next);
            let Some((id, size)) = whole(element(&mut head, self.lost))? else {
                if end - self.next > 12 {
                    (self.next, self.lost) = (end - 3, true);
                }
                break;
            };
            self.lost = false;
            let data = near.at;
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
                let Some(bad) = whole(bad_lacing(&mut near, data, size, end))? else {
                    break;
                };
                if let Some(at) = bad {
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

fn whole<T>(got: io::Result<T>) -> io::Result<Option<T>> {
    match got {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        got => got.map(Some),
    }
}

fn bad_lacing<R: Read + Seek>(
    s: &mut Near<R>,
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
    let at = s.at - 1;
    let (mut one, mut all) = (0i64, 0i64);
    for i in 0..number::<1>(s)? {
        let first = number::<1>(s)?;
        let n = vint(s, first)? as i64;
        one = match i {
            0 => n,
            _ => one + n - ((1i64 << (7 * ((first as u8).leading_zeros() + 1).min(8) - 1)) - 1),
        };
        all += one;
        if matches!(first, 0 | 0xff) || one < 0 || all > size as i64 {
            return Ok(Some(at));
        }
    }
    let head = s.at - data;
    Ok((all as u64 + head > size).then_some(at))
}

pub struct Adts<R> {
    inner: R,
    on: bool,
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

        let mut b = song.clone();
        b[data + 3] |= 6;
        b[data + 4..data + 13].copy_from_slice(&[1, 1, 0xff, 0, 0, 0, 0, 0, 0]);
        assert_eq!(packets(b, None), all, "the other blocks are read");

        let mut b = song.clone();
        let huge = [0xA0, 0xff, 0xA1, 1, 0xff, 0, 0, 0, 0, 0, 0];
        b[from..from + huge.len()].copy_from_slice(&huge);
        assert_eq!(packets(b.clone(), None), 4);
        assert_eq!(packets(b, Some(0)), 4);
    }

    #[test]
    fn block_headers_come_from_the_part_already_read() {
        struct Count(io::Cursor<Vec<u8>>, usize);
        impl Read for Count {
            fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
                self.1 += 1;
                self.0.read(out)
            }
        }
        impl Seek for Count {
            fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
                self.0.seek(to)
            }
        }
        let song = include_bytes!("../tests/fixtures/tone.webm").to_vec();
        let mut s = Checked::new(Count(io::Cursor::new(song.clone()), 0), None);
        let (mut out, mut part) = (Vec::new(), [0; 8192]);
        loop {
            match s.read(&mut part).unwrap() {
                0 => break,
                n => out.extend_from_slice(&part[..n]),
            }
        }
        assert_eq!(out, song);
        assert!(s.inner.1 < packets(song, None), "{} reads", s.inner.1);
    }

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

        let run = |at: usize| at + song[at..].windows(4).position(|w| w == b"trun").unwrap();
        let count = |at: usize| u32::from_be_bytes(song[run(at) + 8..][..4].try_into().unwrap());
        let before: u32 = moofs[..3].iter().map(|at| count(*at)).sum();
        let mut b = song.clone();
        b[run(moofs[3]) + 20..][..4].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(packets(b, None), before as usize);
    }

    #[test]
    fn frames_packed_into_one_block_are_left_alone_when_they_fit() {
        let block = |first: u8, data: usize| {
            let mut b = vec![0x81, 0, 0, 0x86, 2, first, 0xBF];
            b.resize(b.len() + data, 0);
            let len = b.len() as u64;
            let mut near = Near {
                got: &b,
                from: 0,
                at: 0,
                inner: &mut io::empty(),
            };
            bad_lacing(&mut near, 0, len, len).unwrap()
        };
        assert_eq!(block(0x84, 11), None);
        assert_eq!(block(0x84, 7), Some(3));
        assert_eq!(block(0xff, 11), Some(3));
    }

    #[test]
    fn mpeg_2_headers_turn_into_the_ones_symphonia_knows() {
        let frame = |second: u8| {
            [
                0xff, second, 0x50, 0x80, 1, 0xbf, 0xfc, 0xff, 0xf9, 1, 2, 3, 4,
            ]
        };
        let all = |second| [frame(second), frame(second), frame(second)].concat();
        for start in [0, 9] {
            let mut out = Vec::new();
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
                let bad = std::panic::catch_unwind(|| refused(b[..part].to_vec()));
                assert!(!bad.unwrap_or(false), "{:?} {part}", f.path());
            }
        }
    }
}
