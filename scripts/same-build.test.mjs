import { describe, expect, it } from 'vitest';
import { withoutPdbId } from './same-build.mjs';

/** Najmniejszy PE32+ z jedną sekcją i wpisami CodeView oraz REPRO. */
function exe({ stamp, id, code = 0x90 }) {
  const b = Buffer.alloc(0x400);
  const [pe, optional, section, raw] = [0x40, 0x58, 0x148, 0x200];
  b.writeUInt32LE(pe, 0x3c);
  b.writeUInt16LE(1, pe + 6);
  b.writeUInt32LE(stamp, pe + 8);
  b.writeUInt16LE(section - optional, pe + 20);
  b.writeUInt16LE(0x20b, optional);
  b.writeUInt32LE(0x1000, optional + 112 + 48);
  b.writeUInt32LE(56, optional + 112 + 52);
  [0x200, 0x1000, 0x200, raw].forEach((v, i) => b.writeUInt32LE(v, section + 8 + 4 * i));
  [2, 16].forEach((type, i) => {
    const e = raw + 28 * i;
    b.writeUInt32LE(stamp, e + 4);
    b.writeUInt32LE(type, e + 12);
    b.writeUInt32LE(36, e + 16);
    b.writeUInt32LE(raw + 0x80 + 0x40 * i, e + 24);
  });
  b.write('RSDS', raw + 0x80);
  b.fill(id, raw + 0x84, raw + 0x98);
  b.write('zenith.pdb', raw + 0x98);
  b.fill(id, raw + 0xc0, raw + 0xe4);
  b[raw + 0x100] = code;
  return b;
}

describe('same-build', () => {
  const one = withoutPdbId(exe({ stamp: 1, id: 2 }));

  it('ignores only the PDB identity', () => {
    expect(one.equals(withoutPdbId(exe({ stamp: 3, id: 4 })))).toBe(true);
    expect(one.includes('zenith.pdb')).toBe(true);
  });

  it('sees a changed program', () => {
    expect(one.equals(withoutPdbId(exe({ stamp: 1, id: 2, code: 0xcc })))).toBe(false);
  });
});
