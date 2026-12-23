//! Zrzut po awarii idzie do raportu, a w zmiennych wątku bywają ciasteczka i klucze, więc zostają w nim same adresy.
// MiniDumpFilterMemory powinien robić to samo, ale dzisiejszy Windows 11 zostawia stos bez zmian
use std::ops::Range;
use std::path::Path;

const THREADS: u32 = 3;
const MODULES: u32 = 4;
const MEMORY: u32 = 5;
const EXCEPTION: u32 = 6;
// tablice kodu tworzonego w locie: między nimi dbghelp zostawia kawałki sterty, np. ścieżki z nazwą konta
const FUNCTIONS: u32 = 13;
// czasy procesu i nazwa strefy czasowej, której raport nie potrzebuje
const MISC: u32 = 15;
// rejestry wektorowe w CONTEXT: kopiowany napis przechodzi przez nie po 16 bajtów
const VECTORS: Range<usize> = if cfg!(target_arch = "x86") {
    0xcc..0x2cc
} else if cfg!(target_arch = "aarch64") {
    0x110..0x310
} else {
    0x100..0x4a0
};

/// Czyści plik na miejscu. Zrzut, którego nie da się odczytać, znika, bo nie wiadomo, co w nim zostało.
pub fn clean(path: &Path) {
    let cleaned = std::fs::read(path).ok().and_then(|mut dump| {
        strip(&mut dump)?;
        Some(dump)
    });
    if !cleaned.is_some_and(|dump| std::fs::write(path, dump).is_ok()) {
        let _ = std::fs::remove_file(path);
    }
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    Some(u32::from_le_bytes(b.get(at..end)?.try_into().ok()?))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    let end = at.checked_add(8)?;
    Some(u64::from_le_bytes(b.get(at..end)?.try_into().ok()?))
}

fn strip(b: &mut [u8]) -> Option<()> {
    if b.get(..4)? != b"MDMP" {
        return None;
    }
    let (count, dir) = (u32_at(b, 8)? as usize, u32_at(b, 12)? as usize);
    let mut streams = Vec::new();
    for i in 0..count {
        let at = dir + 12 * i;
        let (kind, from) = (u32_at(b, at)?, u32_at(b, at + 8)? as usize);
        if kind == FUNCTIONS || kind == MISC {
            let end = from.checked_add(u32_at(b, at + 4)? as usize)?;
            b.get_mut(from..end)?.fill(0);
            b[at..at + 12].fill(0);
        }
        streams.push((kind, from));
    }
    let stream = |kind| streams.iter().find(|s| s.0 == kind).map(|s| s.1);
    // lista to liczba pozycji, a zaraz za nią same pozycje
    let list = |b: &[u8], kind, size: usize| -> Option<Vec<usize>> {
        let Some(at) = stream(kind) else {
            return Some(Vec::new());
        };
        let n = u32_at(b, at)? as usize;
        let end = at + 4 + n.checked_mul(size)?;
        (end <= b.len()).then(|| (0..n).map(|i| at + 4 + size * i).collect())
    };

    let mut modules = Vec::new();
    for at in list(b, MODULES, 108)? {
        let base = u64_at(b, at)?;
        modules.push(base..base.checked_add(u64::from(u32_at(b, at + 8)?))?);
    }
    let mut memory = Vec::new();
    for at in list(b, MEMORY, 16)? {
        let (base, size) = (u64_at(b, at)?, u32_at(b, at + 8)?);
        let from = u32_at(b, at + 12)? as usize;
        let bytes = from..from + size as usize;
        b.get(bytes.clone())?;
        memory.push((base..base.checked_add(u64::from(size))?, bytes));
    }
    let known = |a: u64| {
        modules.iter().any(|m| m.contains(&a)) || memory.iter().any(|(m, _)| m.contains(&a))
    };
    for (at, bytes) in &memory {
        // kod wokół adresu awarii pochodzi z pliku programu
        if modules.iter().any(|m| m.contains(&at.start)) {
            continue;
        }
        for word in b[bytes.clone()].chunks_mut(size_of::<usize>()) {
            let value = word.iter().rev().fold(0u64, |v, &x| v << 8 | u64::from(x));
            if !known(value) {
                word.fill(0);
            }
        }
    }

    let mut contexts: Vec<usize> = list(b, THREADS, 48)?.iter().map(|at| at + 40).collect();
    contexts.extend(stream(EXCEPTION).map(|at| at + 160));
    for at in contexts {
        let (size, from) = (u32_at(b, at)? as usize, u32_at(b, at + 4)? as usize);
        let context = b.get_mut(from..from + size)?;
        if let Some(vectors) = context.get_mut(VECTORS) {
            vectors.fill(0);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_dump_never_panics() {
        let word = |v: u32| v.to_le_bytes();
        let mut dump = b"MDMP\0\0\0\0".to_vec();
        dump.extend([word(2), word(16)].concat());
        dump.extend([word(MEMORY), word(0), word(40)].concat());
        dump.extend([word(THREADS), word(0), word(60)].concat());
        dump.extend([word(1), word(0x8000), word(0), word(8), word(100)].concat());
        dump.extend([word(1), word(0)].concat());
        dump.resize(200, 0);
        crate::mangled::bytes(&[dump], |b| {
            strip(&mut b.to_vec());
        });
    }

    #[test]
    fn only_addresses_stay_on_the_stack() {
        let word = |v: u64| (v as usize).to_le_bytes().to_vec();
        let (code, frame) = (word(0x1234), word(0x8000));
        let stack = [code.clone(), frame.clone(), b"kanarek!".to_vec()].concat();
        let mut dump = vec![0; 16 + 48];
        dump[..4].copy_from_slice(b"MDMP");
        dump[8] = 4;
        dump[12] = 16;
        let put = |dump: &mut Vec<u8>, i: usize, kind: u32, body: &[u8]| {
            let at = dump.len() as u32;
            let size = body.len() as u32 + 4;
            dump[16 + 12 * i..20 + 12 * i].copy_from_slice(&kind.to_le_bytes());
            dump[20 + 12 * i..24 + 12 * i].copy_from_slice(&size.to_le_bytes());
            dump[24 + 12 * i..28 + 12 * i].copy_from_slice(&at.to_le_bytes());
            dump.extend(1u32.to_le_bytes());
            dump.extend(body);
        };
        let mut module = [0x1000u64.to_le_bytes(), 0x1000u64.to_le_bytes()].concat();
        module.resize(108, 0);
        put(&mut dump, 0, MODULES, &module);
        put(&mut dump, 2, FUNCTIONS, b"kanarek");
        put(&mut dump, 3, MISC, b"kanarek");
        let from = dump.len() + 20;
        let sizes = [stack.len() as u32, from as u32].map(u32::to_le_bytes);
        let memory = [0x8000u64.to_le_bytes().to_vec(), sizes.concat()].concat();
        put(&mut dump, 1, MEMORY, &memory);
        dump.extend(&stack);

        strip(&mut dump).unwrap();
        assert_eq!(dump[from..], [code, frame, vec![0; 8]].concat());
        assert!(!dump.windows(7).any(|w| w == b"kanarek"));
    }

    #[test]
    fn a_damaged_dump_is_refused_instead_of_trusted() {
        let mut dump = *b"MDMP\0\0\0\0\xff\xff\xff\xff\x10\0\0\0";
        assert_eq!(strip(&mut dump), None);
        assert_eq!(strip(&mut b"MD".to_vec()), None);
        let path = std::env::temp_dir().join(format!("zenith-md-{}.dmp", std::process::id()));
        std::fs::write(&path, dump).unwrap();
        clean(&path);
        assert!(!path.exists());
    }
}
