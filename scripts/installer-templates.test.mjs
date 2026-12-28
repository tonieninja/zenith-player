import { readdirSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { expect, it } from 'vitest';

// szablony są wkompilowane w CLI; po jego aktualizacji nasze kopie mogłyby po cichu zostać przy starych
const cli = createRequire(join(import.meta.dirname, '../package.json')).resolve(
  '@tauri-apps/cli/package.json'
);
const scope = join(dirname(cli), '..');
const native = readdirSync(scope)
  .filter((d) => /^cli-(win32|linux|darwin)/.test(d))
  .flatMap((d) => readdirSync(join(scope, d)).map((f) => join(scope, d, f)))
  .find((f) => f.endsWith('.node'));
const bin = native && readFileSync(native).toString('latin1');
const cut = (from, to) => {
  const at = bin?.indexOf(from) ?? -1;
  return at < 0 ? null : bin.slice(at, bin.indexOf(to, at) + to.length).replace(/\r/g, '');
};
const read = (p) => readFileSync(join(import.meta.dirname, '../src-tauri', p), 'latin1');
const names = (text) =>
  new Set([...text.matchAll(/\{\{[#/~]*([^{}~]+)~?\}\}/g)].map((m) => m[1].trim()));

it.runIf(bin)('every value the NSIS template asks for still comes from Tauri', () => {
  const theirs = names(cut('Target {{installer_target}}', 'Function un.SkipIfPassive'));
  const ours = names(read('nsis/installer.nsi'));
  expect([...ours].filter((n) => !theirs.has(n))).toEqual([]);
});

const wix = cut('<?if $(sys.BUILDARCH)="x86"?>', '</Wix>');
it.runIf(wix)('the MSI template differs from the one in Tauri only where we say so', () => {
  const ours = read('wix/main.wxs')
    .replace(/\r/g, '')
    .replace(/^\s*<!-- zenith: [\s\S]*?<!-- \/zenith -->\n/gm, '')
    .replace(/^ *<!-- bez folderu z instalatora EXE.*\n/m, '')
    .trim();
  // MSI nie przejmuje folderu po instalatorze EXE, a LZX zamiast MSZIP zmniejsza go o jedną trzecią
  const theirs = wix
    .replace(
      / *<!-- NOTE: The order of RegistrySearch[\s\S]*?(?= *<RegistrySearch Id="PrevInstallDirWithName")/,
      '        <Property Id="INSTALLDIR">\n'
    )
    .replace('EmbedCab="yes"', 'EmbedCab="yes" CompressionLevel="high"');
  expect(ours).toBe(theirs.trim());
});
