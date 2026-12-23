import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { allowed, licenseList, sbom, sortOut } from './dependencies.mjs';

const lib = (over) => ({
  ecosystem: 'crates.io',
  name: 'serde',
  version: '1.0.0',
  license: 'MIT OR Apache-2.0',
  url: 'https://serde.rs',
  shipped: true,
  vendored: false,
  ...over,
});

describe('dependencies', () => {
  it('takes no npm licenses from a package without dependencies', () => {
    expect(licenseList('No licenses in packages found\n')).toEqual([]);
    expect(licenseList('{"MIT":[{"name":"a"}],"ISC":[{"name":"b"}]}')).toHaveLength(2);
  });

  it('accepts a license only when every required part is compatible', () => {
    for (const ok of [
      'MIT',
      'MIT/Apache-2.0',
      'GPL-2.0-only OR MIT',
      'Apache-2.0 WITH LLVM-exception OR MIT',
      '(MIT OR Apache-2.0) AND Unicode-3.0',
      '(Proprietary OR MIT) AND ISC',
    ])
      expect(allowed(ok), ok).toBe(true);
    for (const bad of ['', null, 'GPL-2.0-only', 'MIT AND SSPL-1.0', '(GPL-2.0-only) AND MIT'])
      expect(allowed(bad), String(bad)).toBe(false);
  });

  it('fails on a shipped vulnerability and only mentions tools and abandoned libraries', () => {
    const info = [{ database_specific: { informational: 'unmaintained' } }];
    const { bad, notes } = sortOut([
      { id: 'RUSTSEC-1', summary: 'overflow', hit: [lib()] },
      { id: 'GHSA-1', aliases: ['RUSTSEC-1'], summary: 'same one', hit: [lib()] },
      { id: 'GHSA-2', aliases: ['CVE-1'], summary: 'npm', hit: [lib({ name: 'react' })] },
      { id: 'RUSTSEC-2', affected: info, summary: 'abandoned', hit: [lib()] },
      { id: 'GHSA-3', summary: 'tool', hit: [lib({ name: 'eslint', shipped: false })] },
    ]);
    expect(bad).toEqual(['serde 1.0.0: RUSTSEC-1 overflow', 'react 1.0.0: GHSA-2 npm']);
    expect(notes).toEqual(['serde 1.0.0: RUSTSEC-2 abandoned', 'eslint 1.0.0: GHSA-3 tool']);
  });

  it('forgives a harmless advisory only in the version it was checked in', () => {
    const at = (version) =>
      sortOut([
        { id: 'RUSTSEC-2026-0293', summary: 's', hit: [lib({ name: 'ringbuf', version })] },
      ]);
    expect(at('0.4.8').bad).toEqual([]);
    expect(at('0.4.9').bad).toHaveLength(1);
  });

  it('writes a component once and marks our changed copies', () => {
    const scoped = lib({ ecosystem: 'npm', name: '@tauri-apps/api' });
    const { components } = sbom(
      [lib(), lib(), scoped, lib({ name: 'wry', vendored: true }), lib({ shipped: false })],
      '5.0.0'
    );
    expect(components.map((c) => c.purl)).toEqual([
      'pkg:cargo/serde@1.0.0',
      'pkg:npm/%40tauri-apps/api@1.0.0',
      'pkg:cargo/wry@1.0.0',
    ]);
    expect(components[2].pedigree.notes).toContain('src-tauri/vendor/wry');
  });
});

it('CI installs the Rust version the repo is pinned to', () => {
  const pinned = /channel = "(.+)"/.exec(readFileSync('rust-toolchain.toml', 'utf8'))[1];
  const dir = '.github/workflows';
  const used = readdirSync(dir).flatMap((f) =>
    [...readFileSync(`${dir}/${f}`, 'utf8').matchAll(/toolchain: ([^ ,}]+)/g)].map((m) => m[1])
  );
  expect(new Set(used)).toEqual(new Set([pinned]));
});
