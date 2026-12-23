//! localStorage okna 4.x (LevelDB). Adresu webhooka i PIN-u pilota 4.x nie odkładało do bazy, a 4.3–4.9 także
//! wartości ponad 4 KB, np. kolejki.
use std::collections::HashMap;
use std::path::Path;

const PAGE: &[u8] = b"_http://tauri.localhost\0";
const BLOCK: usize = 32 << 10;
const MAX_BLOCK: usize = 64 << 20;

/// Numer zapisu i wartość; None to klucz usunięty.
type Found = HashMap<Vec<u8>, (u64, Option<Vec<u8>>)>;

/// Klucze `zenith*` z folderu `leveldb`; uszkodzony plik oddaje to, co było przed uszkodzeniem.
pub fn read(dir: &Path) -> HashMap<String, String> {
    let mut all = Found::new();
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = f.path();
        let kind = path.extension().and_then(|e| e.to_str());
        let Ok(b) = std::fs::read(&path) else {
            continue;
        };
        let _ = match kind {
            Some("log") => log(&b, &mut all),
            Some("ldb" | "sst") => table(&b, &mut all),
            _ => None,
        };
    }
    values(all)
}

fn values(all: Found) -> HashMap<String, String> {
    let page = |(k, (_, v)): (Vec<u8>, (u64, Option<Vec<u8>>))| {
        Some((text(k.strip_prefix(PAGE)?)?, text(&v?)?))
    };
    let zenith = |(k, _): &(String, String)| k.starts_with("zenith");
    all.into_iter().filter_map(page).filter(zenith).collect()
}

/// Przed napisem stoi bajt: 0 to UTF-16, 1 to Latin-1.
fn text(b: &[u8]) -> Option<String> {
    let (kind, b) = b.split_first()?;
    match kind {
        0 => {
            let units = b.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c));
            char::decode_utf16(units).collect::<Result<_, _>>().ok()
        }
        1 => Some(b.iter().map(|&c| c as char).collect()),
        _ => None,
    }
}

fn keep(all: &mut Found, key: &[u8], at: u64, value: Option<&[u8]>) {
    if all.get(key).is_none_or(|old| old.0 < at) {
        all.insert(key.to_vec(), (at, value.map(<[u8]>::to_vec)));
    }
}

fn take<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (head, rest) = b.split_at_checked(n)?;
    *b = rest;
    Some(head)
}

fn number(b: &[u8]) -> u64 {
    b.iter().rev().fold(0, |n, &x| n << 8 | u64::from(x))
}

fn varint(b: &mut &[u8]) -> Option<usize> {
    let mut n = 0;
    for shift in (0..35).step_by(7) {
        let x = take(b, 1)?[0];
        n |= usize::from(x & 0x7f) << shift;
        if x < 0x80 {
            return Some(n);
        }
    }
    None
}

fn log(b: &[u8], all: &mut Found) -> Option<()> {
    let mut batch = Vec::new();
    for mut block in b.chunks(BLOCK) {
        while block.len() >= 7 {
            let head = take(&mut block, 7)?;
            let part = take(&mut block, number(&head[4..6]) as usize)?;
            // 1 cały zapis, 2 początek, 3 środek, 4 koniec; reszta to puste miejsce na końcu bloku
            match head[6] {
                1 | 2 => batch = part.to_vec(),
                3 | 4 => batch.extend_from_slice(part),
                _ => break,
            }
            if matches!(head[6], 1 | 4) {
                changes(&batch, all)?;
            }
        }
    }
    Some(())
}

fn changes(mut b: &[u8], all: &mut Found) -> Option<()> {
    let mut at = number(take(&mut b, 8)?);
    take(&mut b, 4)?;
    while !b.is_empty() {
        let put = take(&mut b, 1)?[0] == 1;
        let n = varint(&mut b)?;
        let key = take(&mut b, n)?;
        let value = if put {
            let n = varint(&mut b)?;
            Some(take(&mut b, n)?)
        } else {
            None
        };
        keep(all, key, at, value);
        at += 1;
    }
    Some(())
}

fn table(file: &[u8], all: &mut Found) -> Option<()> {
    let mut foot = &file[file.len().checked_sub(48)?..];
    // pierwszy adres w stopce prowadzi do metadanych
    varint(&mut foot)?;
    varint(&mut foot)?;
    let index = block(file, &mut foot)?;
    each(&index, |_, mut at| {
        let data = block(file, &mut at)?;
        each(&data, |key, value| {
            let (key, tag) = key.split_at_checked(key.len().checked_sub(8)?)?;
            let tag = number(tag);
            keep(all, key, tag >> 8, (tag & 0xff == 1).then_some(value));
            Some(())
        })
    })
}

fn block(file: &[u8], at: &mut &[u8]) -> Option<Vec<u8>> {
    let (from, n) = (varint(at)?, varint(at)?);
    let mut rest = file.get(from..)?;
    let raw = take(&mut rest, n)?;
    match rest.first()? {
        0 => Some(raw.to_vec()),
        1 => snappy(raw),
        _ => None,
    }
}

fn each(b: &[u8], mut f: impl FnMut(&[u8], &[u8]) -> Option<()>) -> Option<()> {
    let restarts = number(&b[b.len().checked_sub(4)?..]) as usize;
    let mut b = b.get(
        ..b.len()
            .checked_sub(restarts.checked_mul(4)?.checked_add(4)?)?,
    )?;
    let mut key = Vec::new();
    while !b.is_empty() {
        let (shared, own, n) = (varint(&mut b)?, varint(&mut b)?, varint(&mut b)?);
        key.truncate(shared);
        key.extend_from_slice(take(&mut b, own)?);
        // zły blok nie zabiera ze sobą następnych
        let _ = f(&key, take(&mut b, n)?);
    }
    Some(())
}

fn snappy(mut b: &[u8]) -> Option<Vec<u8>> {
    let size = varint(&mut b).filter(|n| *n <= MAX_BLOCK)?;
    let mut out = Vec::with_capacity(size);
    while !b.is_empty() && out.len() < size {
        let tag = usize::from(take(&mut b, 1)?[0]);
        let n = tag >> 2;
        let (len, back) = match tag & 3 {
            0 => {
                let n = match n {
                    0..60 => n,
                    _ => number(take(&mut b, n - 59)?) as usize,
                };
                out.extend_from_slice(take(&mut b, n.checked_add(1)?)?);
                continue;
            }
            1 => (
                4 + (n & 7),
                tag >> 5 << 8 | usize::from(take(&mut b, 1)?[0]),
            ),
            2 => (n + 1, number(take(&mut b, 2)?) as usize),
            _ => (n + 1, number(take(&mut b, 4)?) as usize),
        };
        let from = out.len().checked_sub(back).filter(|_| back > 0)?;
        for i in from..from + len {
            out.push(out[i]);
        }
    }
    (out.len() == size).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // pliki zapisał Chromium: pierwszy start zostawił tabelę, drugi zmienił PIN i `zenith_note` w dzienniku
    const TABLE: &[u8] = include_bytes!("../tests/fixtures/leveldb-table.bin");
    const LOG: &[u8] = include_bytes!("../tests/fixtures/leveldb-log.bin");

    #[test]
    fn values_left_by_the_old_window_are_read_with_their_last_change() {
        let mut all = Found::new();
        log(LOG, &mut all).unwrap();
        table(TABLE, &mut all).unwrap();
        let mut got = values(all);
        assert_eq!(got.remove("zenith_big"), Some("żółć".repeat(9000)));
        let list = got.remove("zenith_list").unwrap();
        assert_eq!(list, format!("[{}1]", "1,".repeat(40)));
        let want = [
            ("zenith_webhook_url", "https://example.com/hook"),
            ("zenith_remote_pin", "111222"),
            ("zenith_note", "naïve"),
            ("zenith_title", "Zażółć 夜"),
        ];
        assert_eq!(got, want.map(|(k, v)| (k.into(), v.into())).into());
    }

    #[test]
    fn cut_and_damaged_files_never_panic() {
        for cut in 0..LOG.len() {
            log(&LOG[..cut], &mut Found::new());
        }
        for i in 0..TABLE.len() {
            let mut b = TABLE.to_vec();
            b[i] ^= 0xff;
            table(&b, &mut Found::new());
            table(&TABLE[..i], &mut Found::new());
        }
        assert!(read(Path::new("no such folder")).is_empty());
    }
}
