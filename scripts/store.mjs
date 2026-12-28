// store/<id>/{manifest.json,main.js} and store/themes.json -> store.json, the file Zenith downloads for its store
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const PERMISSIONS = ['player', 'storage'];
const SKINS = [
  '',
  'coral',
  'fjord',
  'pixel',
  'contrast',
  'mono',
  'gazette',
  'brut',
  'glass',
  'hifi',
  'mochi',
  'blueprint',
];

export function look(t) {
  const bad = (why) => {
    throw new Error(`theme ${t.name}: ${why}`);
  };
  if (!t.name?.trim() || t.name.length > 30) bad('name: 1-30 characters');
  if (!SKINS.includes(t.skin ?? '')) bad(`unknown skin ${t.skin}`);
  for (const key of ['primary', 'secondary', ...(t.tint ? ['tint'] : [])]) {
    if (!/^#[0-9a-f]{6}$/.test(t[key])) bad(`${key} is not a lowercase #rrggbb`);
  }
  return t;
}

export function item(id, manifest, code) {
  const bad = (why) => {
    throw new Error(`store/${id}: ${why}`);
  };
  if (manifest.id !== id) bad(`id is ${manifest.id}, it must match the folder`);
  if (!/^[a-z0-9][a-z0-9-]{0,39}$/.test(id)) bad('id: 1-40 characters a-z, 0-9 and -');
  for (const key of ['name', 'version', 'author', 'description', 'minZenith']) {
    if (!manifest[key]?.trim()) bad(`${key} is missing`);
  }
  if (manifest.name.length > 60 || manifest.description.length > 300)
    bad('name or description is too long');
  if (!/^\d+(\.\d+){1,2}$/.test(manifest.version)) bad('version: digits and dots');
  if (!Number.isInteger(manifest.apiVersion)) bad('apiVersion is missing');
  const odd = (manifest.permissions ?? []).find((p) => !PERMISSIONS.includes(p));
  if (odd) bad(`unknown permission ${odd}`);
  if (!code.trim() || code.length > 512 * 1024) bad('main.js is empty or over 512 KB');
  return { ...manifest, main: 'main.js', code };
}

export function store(dir) {
  const plugins = readdirSync(dir, { withFileTypes: true })
    .filter((d) => d.isDirectory())
    .map((d) => {
      const read = (name) => readFileSync(join(dir, d.name, name), 'utf8');
      return item(d.name, JSON.parse(read('manifest.json')), read('main.js'));
    })
    .sort((a, b) => a.name.localeCompare(b.name));
  const themes = JSON.parse(readFileSync(join(dir, 'themes.json'), 'utf8')).map(look);
  return { plugins, themes };
}

if (process.argv[2]) {
  const body = JSON.stringify(store('store'));
  if (body.length > 2_000_000) throw new Error('over 2 MB, Zenith will refuse it');
  writeFileSync(process.argv[2], body);
}
