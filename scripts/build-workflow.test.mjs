import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, it } from 'vitest';

const read = (p) => readFileSync(join(import.meta.dirname, '..', p), 'utf8').replace(/\r/g, '');
const workflow = read('.github/workflows/build.yml');
const appimage = read('scripts/build-appimage.sh');

it('release signatures carry the version the updater asks for', () => {
  const signs = `${workflow}\n${appimage}`.split('\n').filter((l) => /signer sign /.test(l));
  expect(signs.length).toBeGreaterThan(3);
  expect(signs.filter((l) => !l.includes('--app-version'))).toEqual([]);
});

it('releases carry the native window with the real profile', () => {
  expect(workflow).not.toMatch(/tauri build/);
  const steps = workflow.split(/\n {6}- /).filter((s) => /\$APP_BUILD/.test(s));
  expect(steps).toHaveLength(3);
  for (const s of steps) {
    expect(s).toContain('ZENITH_APP_ID: com.zenithplayer.desktop');
    expect(s).toContain('scripts/release-flags.sh');
  }
  expect(appimage).toContain('ZENITH_APP_ID=com.zenithplayer.desktop cargo build');
  expect(read('app/Cargo.toml')).toMatch(/\[\[bin\]\]\nname = "zenith-player"/);
});

it('the rustc wrapper still knows the crate with the generated window code', () => {
  const crate = /^name = "(.+)"/m.exec(read('app/ui/Cargo.toml'))[1].replaceAll('-', '_');
  expect(read('scripts/rustc-ui.rs')).toContain(`name == "${crate}"`);
  expect(read('scripts/release-flags.sh')).toContain('export RUSTC_WRAPPER=');
});

it('every manifest carries the same version', () => {
  const json = ['package.json', 'src-tauri/tauri.conf.json'].map(
    (p) => JSON.parse(read(p)).version
  );
  const toml = ['app', 'app/ui', 'src-tauri'].map(
    (d) => read(`${d}/Cargo.toml`).match(/^version = "(.+)"/m)[1]
  );
  expect(new Set([...json, ...toml]).size).toBe(1);
});
