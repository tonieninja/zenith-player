// link.exe miesza do identyfikatora PDB losową nazwę katalogu tymczasowego rustc, więc przed porównaniem go zerujemy
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const CODEVIEW = 2;
const REPRO = 16;

export function withoutPdbId(file) {
  const b = Buffer.from(file);
  const pe = b.readUInt32LE(0x3c);
  const optional = pe + 24;
  b.fill(0, pe + 8, pe + 12);
  b.fill(0, optional + 64, optional + 68);
  // katalogi danych leżą za nagłówkiem o innej długości w PE32 i PE32+; debug jest siódmy
  const debug = optional + (b.readUInt16LE(optional) === 0x20b ? 112 : 96) + 6 * 8;
  const [rva, size] = [b.readUInt32LE(debug), b.readUInt32LE(debug + 4)];
  const sections = optional + b.readUInt16LE(pe + 20);
  let at = -1;
  for (let i = 0; i < b.readUInt16LE(pe + 6); i++) {
    const s = sections + 40 * i;
    const [length, start, raw] = [8, 12, 20].map((o) => b.readUInt32LE(s + o));
    if (rva >= start && rva < start + length) at = raw + rva - start;
  }
  if (at < 0) throw new Error('no debug directory');
  for (let e = at; e < at + size; e += 28) {
    b.fill(0, e + 4, e + 8);
    const type = b.readUInt32LE(e + 12);
    const data = b.readUInt32LE(e + 24);
    // za „RSDS” jest GUID i numer wersji PDB, a dalej nazwa pliku, która ma się zgadzać
    if (type === CODEVIEW) b.fill(0, data + 4, data + 24);
    if (type === REPRO) b.fill(0, data, data + b.readUInt32LE(e + 16));
  }
  return b;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const [a, b] = process.argv.slice(2).map((f) => withoutPdbId(readFileSync(f)));
  if (!a.equals(b)) {
    console.error('the builds differ');
    process.exit(1);
  }
}
