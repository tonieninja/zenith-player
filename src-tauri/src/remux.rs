// przerabia teledysk na plik, który Windows umie przewijać

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

struct Sample {
    dur: u32,
    size: u32,
    sync: bool,
    cto: i64,
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

fn children(mut b: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    while b.len() >= 8 {
        let kind: [u8; 4] = [b[4], b[5], b[6], b[7]];
        let (head, size) = match be32(b, 0).unwrap_or(0) {
            0 => (8, b.len() as u64),
            1 => match be64(b, 8) {
                Some(s) => (16, s),
                None => break,
            },
            s => (8, s as u64),
        };
        if size < head as u64 || size > b.len() as u64 {
            break;
        }
        out.push((kind, &b[head..size as usize]));
        b = &b[size as usize..];
    }
    out
}

fn find<'a>(b: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    children(b)
        .into_iter()
        .find(|(k, _)| k == kind)
        .map(|(_, v)| v)
}

fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 8);
    v.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
    v.extend_from_slice(kind);
    v.extend_from_slice(body);
    v
}

fn full(kind: &[u8; 4], version: u8, body: &[u8]) -> Vec<u8> {
    let mut b = vec![version, 0, 0, 0];
    b.extend_from_slice(body);
    bx(kind, &b)
}

fn with_duration(body: &[u8], v0_at: usize, v1_at: usize, dur: u64) -> Option<Vec<u8>> {
    let mut b = body.to_vec();
    if body.first() == Some(&1) {
        b.get_mut(v1_at..v1_at + 8)?
            .copy_from_slice(&dur.to_be_bytes());
    } else {
        let d = u32::try_from(dur).unwrap_or(u32::MAX);
        b.get_mut(v0_at..v0_at + 4)?
            .copy_from_slice(&d.to_be_bytes());
    }
    Some(b)
}

fn timescale(body: &[u8]) -> Option<u32> {
    be32(body, if body.first() == Some(&1) { 20 } else { 12 })
}

const MAX_SAMPLES: usize = 1 << 17;
const MAX_BOX: u64 = 32 << 20;
const MAX_SPANS: usize = 400;

type Chunk = (u64, u32);
type Edit<'a> = &'a dyn Fn(&[u8; 4], &[u8]) -> Option<Option<Vec<u8>>>;

fn samples(moov: &[u8], moofs: &[(u64, Vec<u8>)]) -> Option<(Vec<Sample>, Vec<Chunk>)> {
    let trex = find(moov, b"mvex").and_then(|m| find(m, b"trex"));
    let def = |at| trex.and_then(|t| be32(t, at)).unwrap_or(0);
    let (d_dur, d_size, d_flags) = (def(12), def(16), def(20));
    let (mut out, mut chunks) = (Vec::new(), Vec::new());
    for (at, moof) in moofs {
        for (_, traf) in children(moof).into_iter().filter(|(k, _)| k == b"traf") {
            let tfhd = find(traf, b"tfhd")?;
            let fl = be32(tfhd, 0)? & 0xff_ffff;
            let (mut p, mut base) = (8, *at);
            let (mut dur, mut size, mut flags) = (d_dur, d_size, d_flags);
            if fl & 0x01 != 0 {
                base = be64(tfhd, p)?;
                p += 8;
            }
            if fl & 0x02 != 0 {
                p += 4;
            }
            if fl & 0x08 != 0 {
                dur = be32(tfhd, p)?;
                p += 4;
            }
            if fl & 0x10 != 0 {
                size = be32(tfhd, p)?;
                p += 4;
            }
            if fl & 0x20 != 0 {
                flags = be32(tfhd, p)?;
            }
            let mut next = base;
            for (_, trun) in children(traf).into_iter().filter(|(k, _)| k == b"trun") {
                let tf = be32(trun, 0)? & 0xff_ffff;
                let n = be32(trun, 4)?;
                let mut p = 8;
                let mut start = next;
                if tf & 0x01 != 0 {
                    start = base.checked_add_signed(be32(trun, p)? as i32 as i64)?;
                    p += 4;
                }
                let mut first = None;
                if tf & 0x04 != 0 {
                    first = Some(be32(trun, p)?);
                    p += 4;
                }
                let mut total = 0u64;
                if out.len() + n as usize > MAX_SAMPLES {
                    return None;
                }
                for i in 0..n {
                    let mut s = (
                        dur,
                        size,
                        if i == 0 {
                            first.unwrap_or(flags)
                        } else {
                            flags
                        },
                        0i64,
                    );
                    for (bit, slot) in [(0x100, 0), (0x200, 1), (0x400, 2), (0x800, 3)] {
                        if tf & bit == 0 {
                            continue;
                        }
                        let v = be32(trun, p)?;
                        p += 4;
                        match slot {
                            0 => s.0 = v,
                            1 => s.1 = v,
                            2 => s.2 = v,
                            _ => {
                                s.3 = if trun[0] == 0 {
                                    v as i64
                                } else {
                                    v as i32 as i64
                                }
                            }
                        }
                    }
                    total += s.1 as u64;
                    out.push(Sample {
                        dur: s.0,
                        size: s.1,
                        sync: s.2 & 0x1_0000 == 0,
                        cto: s.3,
                    });
                }
                chunks.push((start, n));
                next = start + total;
            }
        }
    }
    (!out.is_empty()).then_some((out, chunks))
}

fn runs<T: PartialEq + Copy>(items: impl Iterator<Item = T>) -> Vec<(u32, T)> {
    let mut out: Vec<(u32, T)> = Vec::new();
    for x in items {
        match out.last_mut() {
            Some((n, y)) if *y == x => *n += 1,
            _ => out.push((1, x)),
        }
    }
    out
}

fn stbl(stsd: &[u8], s: &[Sample], chunks: &[(u64, u32)]) -> Vec<u8> {
    let count = |n: usize| (n as u32).to_be_bytes();
    let mut body = bx(b"stsd", stsd);
    let stts = runs(s.iter().map(|x| x.dur));
    let mut b = count(stts.len()).to_vec();
    stts.iter()
        .for_each(|(n, d)| b.extend([n.to_be_bytes(), d.to_be_bytes()].concat()));
    body.extend(full(b"stts", 0, &b));
    if s.iter().any(|x| x.cto != 0) {
        let neg = s.iter().any(|x| x.cto < 0);
        let ctts = runs(s.iter().map(|x| x.cto));
        let mut b = count(ctts.len()).to_vec();
        ctts.iter()
            .for_each(|(n, o)| b.extend([n.to_be_bytes(), (*o as i32).to_be_bytes()].concat()));
        body.extend(full(b"ctts", u8::from(neg), &b));
    }
    if s.iter().any(|x| !x.sync) {
        let sync: Vec<u32> = (1..)
            .zip(s)
            .filter(|(_, x)| x.sync)
            .map(|(i, _)| i)
            .collect();
        let mut b = count(sync.len()).to_vec();
        sync.iter().for_each(|i| b.extend(i.to_be_bytes()));
        body.extend(full(b"stss", 0, &b));
    }
    let mut b = [0u32.to_be_bytes(), count(s.len())].concat();
    s.iter().for_each(|x| b.extend(x.size.to_be_bytes()));
    body.extend(full(b"stsz", 0, &b));
    let mut stsc: Vec<(u32, u32)> = Vec::new();
    for (i, (_, n)) in (1u32..).zip(chunks) {
        if stsc.last().map(|l| l.1) != Some(*n) {
            stsc.push((i, *n));
        }
    }
    let mut b = count(stsc.len()).to_vec();
    stsc.iter().for_each(|(c, n)| {
        b.extend([c.to_be_bytes(), n.to_be_bytes(), 1u32.to_be_bytes()].concat())
    });
    body.extend(full(b"stsc", 0, &b));
    let mut b = count(chunks.len()).to_vec();
    chunks.iter().for_each(|(o, _)| b.extend(o.to_be_bytes()));
    body.extend(full(b"co64", 0, &b));
    bx(b"stbl", &body)
}

fn rebuild(moov: &[u8], moofs: &[(u64, Vec<u8>)]) -> Option<Vec<u8>> {
    let traks: Vec<&[u8]> = children(moov)
        .into_iter()
        .filter(|(k, _)| k == b"trak")
        .map(|(_, v)| v)
        .collect();
    let [trak] = traks[..] else { return None };
    let (s, chunks) = samples(moov, moofs)?;
    let mdia = find(trak, b"mdia")?;
    let minf = find(mdia, b"minf")?;
    let media_dur: u64 = s.iter().map(|x| x.dur as u64).sum();
    let media_ts = timescale(find(mdia, b"mdhd")?)?.max(1) as u128;
    let movie_ts = timescale(find(moov, b"mvhd")?)? as u128;
    let movie_dur = (media_dur as u128 * movie_ts / media_ts) as u64;
    let new_stbl = stbl(find(find(minf, b"stbl")?, b"stsd")?, &s, &chunks);
    let map = |b: &[u8], f: Edit| -> Option<Vec<u8>> {
        let mut out = Vec::new();
        for (k, v) in children(b) {
            if let Some(x) = f(&k, v)? {
                out.extend(x);
            }
        }
        Some(out)
    };
    let minf = map(minf, &|k, v| {
        Some(Some(if k == b"stbl" {
            new_stbl.clone()
        } else {
            bx(k, v)
        }))
    })?;
    let mdia = map(mdia, &|k, v| {
        Some(Some(match k {
            b"mdhd" => bx(k, &with_duration(v, 16, 24, media_dur)?),
            b"minf" => bx(k, &minf),
            _ => bx(k, v),
        }))
    })?;
    let trak = map(trak, &|k, v| {
        Some(match k {
            b"tkhd" => Some(bx(k, &with_duration(v, 20, 28, movie_dur)?)),
            b"mdia" => Some(bx(k, &mdia)),
            b"edts" => None,
            _ => Some(bx(k, v)),
        })
    })?;
    let moov = map(moov, &|k, v| {
        Some(match k {
            b"mvhd" => Some(bx(k, &with_duration(v, 16, 24, movie_dur)?)),
            b"trak" => Some(bx(k, &trak)),
            b"mvex" => None,
            _ => Some(bx(k, v)),
        })
    })?;
    Some(bx(b"moov", &moov))
}

pub fn defragment(path: &Path) -> io::Result<bool> {
    let mut f = File::options().read(true).write(true).open(path)?;
    let len = f.metadata()?.len();
    let mut top: Vec<(u64, u64, u64, [u8; 4])> = Vec::new();
    let mut at = 0u64;
    while at + 8 <= len {
        f.seek(SeekFrom::Start(at))?;
        let mut h = [0u8; 16];
        f.read_exact(&mut h[..8])?;
        let kind = [h[4], h[5], h[6], h[7]];
        let (head, size) = match u32::from_be_bytes([h[0], h[1], h[2], h[3]]) {
            0 => (8, len - at),
            1 => {
                f.read_exact(&mut h[8..])?;
                (
                    16,
                    u64::from_be_bytes([h[8], h[9], h[10], h[11], h[12], h[13], h[14], h[15]]),
                )
            }
            s => (8, s as u64),
        };
        if size < head || size > len - at {
            return Ok(false);
        }
        if matches!(&kind, b"moov" | b"moof") && size > MAX_BOX {
            return Ok(false);
        }
        if matches!(&kind, b"moov" | b"moof" | b"sidx" | b"mfra") {
            top.push((at, head, size, kind));
        }
        at += size;
    }
    let mut read = |at: u64, head: u64, size: u64| -> io::Result<Vec<u8>> {
        f.seek(SeekFrom::Start(at + head))?;
        let mut v = vec![0; (size - head) as usize];
        f.read_exact(&mut v)?;
        Ok(v)
    };
    let Some(&(m_at, m_head, m_size, _)) = top.iter().find(|b| &b.3 == b"moov") else {
        return Ok(false);
    };
    let moov = read(m_at, m_head, m_size)?;
    let mut moofs = Vec::new();
    for &(at, head, size, _) in top.iter().filter(|b| &b.3 == b"moof") {
        moofs.push((at, read(at, head, size)?));
    }
    if moofs.is_empty() {
        return Ok(false);
    }
    let Some(new_moov) = rebuild(&moov, &moofs) else {
        return Ok(false);
    };
    f.seek(SeekFrom::End(0))?;
    f.write_all(&new_moov)?;
    for &(at, ..) in top
        .iter()
        .filter(|b| matches!(&b.3, b"moov" | b"moof" | b"sidx" | b"mfra"))
    {
        f.seek(SeekFrom::Start(at + 4))?;
        f.write_all(b"free")?;
    }
    f.flush()?;
    Ok(true)
}

pub fn front(
    head: &[u8],
    total: u64,
    read: impl Fn(u64, u64) -> io::Result<Vec<u8>> + Sync,
) -> io::Result<Option<Vec<u8>>> {
    let bad = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what);
    let mut end = 0u64;
    let (mut moov, mut sidx) = (None, None);
    for (kind, body) in children(head) {
        end += body.len() as u64 + 8;
        match &kind {
            b"moov" => moov = Some(body),
            b"sidx" => {
                sidx = Some(body);
                break;
            }
            _ => {}
        }
    }
    let (Some(moov), Some(sidx)) = (moov, sidx) else {
        return Ok(None);
    };
    let spans = fragments(sidx, end, total).ok_or_else(|| bad("sidx"))?;
    if spans.len() > MAX_SPANS {
        return Err(bad("length"));
    }
    let moofs = std::sync::Mutex::new(Vec::with_capacity(spans.len()));
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        let work = || -> io::Result<()> {
            while let Some(&(at, size)) =
                spans.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
            {
                let mut b = read(at, size.min(16 << 10))?;
                let len = be32(&b, 0).unwrap_or(0) as u64;
                if len < 8 || len > size.min(MAX_BOX) || b.get(4..8) != Some(b"moof") {
                    return Err(bad("moof"));
                }
                if len > b.len() as u64 {
                    b = read(at, len)?;
                }
                let body = b.get(8..len as usize).ok_or_else(|| bad("moof"))?;
                moofs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push((at, body.to_vec()));
            }
            Ok(())
        };
        let all: Vec<_> = (0..6).map(|_| s.spawn(work)).collect();
        all.into_iter()
            .try_for_each(|t| t.join().unwrap_or_else(|_| Err(bad("moof"))))
    })?;
    let mut moofs = moofs.into_inner().unwrap_or_else(|p| p.into_inner());
    moofs.sort_unstable_by_key(|m| m.0);
    let ftyp = bx(b"ftyp", b"mp42\0\0\0\0mp42isom");
    let size = rebuild(moov, &moofs).ok_or_else(|| bad("moov"))?.len();
    let shift = (ftyp.len() + size + 16) as u64;
    moofs.iter_mut().for_each(|m| m.0 += shift);
    let moov = rebuild(moov, &moofs).ok_or_else(|| bad("moov"))?;
    let mut out = [ftyp, moov, 1u32.to_be_bytes().to_vec(), b"mdat".to_vec()].concat();
    out.extend((total + 16).to_be_bytes());
    Ok(Some(out))
}

fn fragments(sidx: &[u8], end: u64, total: u64) -> Option<Vec<(u64, u64)>> {
    let (skip, at) = match sidx.first()? {
        0 => (be32(sidx, 16)? as u64, 22),
        _ => (be64(sidx, 20)?, 30),
    };
    let n = u16::from_be_bytes(sidx.get(at..at + 2)?.try_into().ok()?);
    let mut from = end.checked_add(skip)?;
    (0..n as usize)
        .map(|i| {
            let size = be32(sidx, at + 2 + i * 12)?;
            let one = (from, size as u64);
            from += size as u64;
            (size >> 31 == 0 && from <= total).then_some(one)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fragmented() -> Vec<u8> {
        let mvhd = full(
            b"mvhd",
            0,
            &[
                [0u8; 8].as_slice(),
                &1000u32.to_be_bytes(),
                &0u32.to_be_bytes(),
                &[0u8; 80],
            ]
            .concat(),
        );
        let tkhd = full(b"tkhd", 0, &[0u8; 80]);
        let mdhd = full(
            b"mdhd",
            0,
            &[
                [0u8; 8].as_slice(),
                &90000u32.to_be_bytes(),
                &0u32.to_be_bytes(),
                &[0u8; 4],
            ]
            .concat(),
        );
        let stbl = bx(
            b"stbl",
            &[bx(b"stsd", &[0u8; 8]), full(b"stts", 0, &[0; 4])].concat(),
        );
        let mdia = bx(
            b"mdia",
            &[mdhd, bx(b"hdlr", &[0u8; 20]), bx(b"minf", &stbl)].concat(),
        );
        let trex = full(
            b"trex",
            0,
            &[1u32, 1, 3000, 0, 0x1_0000]
                .iter()
                .flat_map(|v| v.to_be_bytes())
                .collect::<Vec<_>>(),
        );
        let moov = bx(
            b"moov",
            &[
                mvhd,
                bx(b"trak", &[tkhd, bx(b"edts", &[0; 4]), mdia].concat()),
                bx(b"mvex", &trex),
            ]
            .concat(),
        );
        let mut file = [bx(b"ftyp", b"dash"), moov].concat();
        for sizes in [[5u32, 3], [4, 6]] {
            let tfhd = [0x0002_0000u32, 1]
                .iter()
                .flat_map(|v| v.to_be_bytes())
                .collect::<Vec<_>>();
            let trun_len = 8 + 24;
            let traf_len = 8 + (8 + tfhd.len()) + trun_len;
            let moof_len = 8 + 16 + traf_len;
            let trun = [
                0x0000_0205u32,
                2,
                (moof_len + 8) as u32,
                0,
                sizes[0],
                sizes[1],
            ]
            .iter()
            .flat_map(|v| v.to_be_bytes())
            .collect::<Vec<_>>();
            let moof = bx(
                b"moof",
                &[
                    full(b"mfhd", 0, &[0; 4]),
                    bx(b"traf", &[bx(b"tfhd", &tfhd), bx(b"trun", &trun)].concat()),
                ]
                .concat(),
            );
            assert_eq!(moof.len(), moof_len);
            file.extend(moof);
            file.extend(bx(b"mdat", &vec![7u8; (sizes[0] + sizes[1]) as usize]));
        }
        file
    }

    #[test]
    fn a_fragmented_mp4_from_the_net_plays_through_a_front_with_its_sample_table() {
        let plain = fragmented();
        let boxes = children(&plain);
        let at = 16 + boxes[0].1.len() + boxes[1].1.len();
        let sizes: Vec<u32> = (0..2)
            .map(|i| (boxes[2 + i * 2].1.len() + boxes[3 + i * 2].1.len() + 16) as u32)
            .collect();
        let mut index = [
            [1u32, 90000, 0, 0].map(u32::to_be_bytes).concat(),
            vec![0, 0, 0, 2],
        ]
        .concat();
        for s in &sizes {
            index.extend([*s, 3000, 0].map(u32::to_be_bytes).concat());
        }
        let file = [&plain[..at], &full(b"sidx", 0, &index), &plain[at..]].concat();
        let read = |from: u64, n: u64| {
            let from = from as usize;
            Ok(file[from..(from + n as usize).min(file.len())].to_vec())
        };
        let total = file.len() as u64;
        let front = super::front(&file, total, read).unwrap().unwrap();
        let whole = [front.clone(), file.clone()].concat();
        let top: Vec<[u8; 4]> = children(&front).iter().map(|(k, _)| *k).collect();
        assert_eq!(
            top,
            [*b"ftyp", *b"moov"],
            "mdat header needs the file behind it"
        );
        assert_eq!(children(&whole).last().unwrap().0, *b"mdat");
        let moov = children(&whole)[1].1;
        let trak = find(moov, b"trak").unwrap();
        let minf = find(find(trak, b"mdia").unwrap(), b"minf").unwrap();
        let co64 = find(find(minf, b"stbl").unwrap(), b"co64").unwrap();
        for i in 0..2 {
            let from = be64(co64, 8 + i * 8).unwrap() as usize;
            assert_eq!(
                whole[from - 4..from + 8],
                *b"mdat\x07\x07\x07\x07\x07\x07\x07\x07"
            );
        }
        assert!(super::front(&plain, plain.len() as u64, read)
            .unwrap()
            .is_none());
        assert!(super::front(&file, total - 1, read).is_err());
    }

    #[test]
    fn box_size_from_a_hostile_file_cannot_wrap_or_loop() {
        let path =
            std::env::temp_dir().join(format!("zenith-remux-wrap-{}.mp4", std::process::id()));
        let mut file = bx(b"ftyp", &[]);
        file.extend_from_slice(&1u32.to_be_bytes());
        file.extend_from_slice(b"moof");
        file.extend_from_slice(&(u64::MAX - 7).to_be_bytes());
        std::fs::write(&path, file).unwrap();
        let fixed = defragment(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(!fixed);
    }

    #[test]
    fn fragmented_mp4_gets_a_sample_table() {
        let path =
            std::env::temp_dir().join(format!("zenith-remux-test-{}.mp4", std::process::id()));
        std::fs::write(&path, fragmented()).unwrap();
        assert!(defragment(&path).unwrap());
        let file = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let kinds: Vec<[u8; 4]> = children(&file).iter().map(|(k, _)| *k).collect();
        assert_eq!(
            kinds,
            [*b"ftyp", *b"free", *b"free", *b"mdat", *b"free", *b"mdat", *b"moov"]
        );
        let moov = children(&file).last().unwrap().1;
        assert!(find(moov, b"mvex").is_none());
        assert_eq!(be32(find(moov, b"mvhd").unwrap(), 16), Some(133));
        let trak = find(moov, b"trak").unwrap();
        assert!(find(trak, b"edts").is_none());
        let stbl = find(
            find(find(trak, b"mdia").unwrap(), b"minf").unwrap(),
            b"stbl",
        )
        .unwrap();
        let stsz = find(stbl, b"stsz").unwrap();
        assert_eq!(
            (3..7)
                .map(|i| be32(stsz, i * 4).unwrap())
                .collect::<Vec<_>>(),
            [5, 3, 4, 6]
        );
        assert_eq!(be32(find(stbl, b"stss").unwrap(), 8), Some(1));
        let co64 = find(stbl, b"co64").unwrap();
        let first = be64(co64, 8).unwrap() as usize;
        let mdat_at = file.windows(4).position(|w| w == b"mdat").unwrap() + 4;
        assert_eq!(first, mdat_at);
        assert_eq!(
            be32(find(stbl, b"stsc").unwrap(), 4),
            Some(1),
            "jeden wpis: po 2 próbki w kawałku"
        );
    }
}
