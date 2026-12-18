// Ikony lucide-react, których używa frontend, jako pliki SVG dla Slinta (tryb pasów nie rysuje Path).
// Uruchomienie z katalogu repo: node app/scripts/icons.mjs
import { readFileSync, readdirSync, statSync, writeFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const root = process.cwd();
const lucide = join(root, 'node_modules/lucide-react/dist/esm');
const out = join(root, 'app/ui/icons');
// grubości inne niż domyślne 2, z miejsc wywołania (np. przyciski okna w TitleBar.tsx)
const extra = { Minus: [2.25], Square: [2.25], Maximize2: [2.25], X: [2.25] };
// fill="currentColor" z miejsc wywołania; Pause ma tam strokeWidth={0}
const filled = { Play: 2, Pause: 0, Heart: 2, Star: 2 };

const files = (dir) =>
  readdirSync(dir).flatMap((f) => {
    const p = join(dir, f);
    return statSync(p).isDirectory() ? files(p) : /\.tsx?$/.test(f) ? [p] : [];
  });

const used = new Set();
for (const f of files(join(root, 'src'))) {
  for (const m of readFileSync(f, 'utf8').matchAll(/import\s*{([^}]*)}\s*from\s*'lucide-react'/g)) {
    for (const part of m[1].split(',')) {
      const name = part
        .trim()
        .replace(/^type\s+/, '')
        .split(/\s+as\s+/)[0];
      if (name) used.add(name);
    }
  }
}

const index = readFileSync(join(lucide, 'lucide-react.mjs'), 'utf8');
const fileOf = new Map();
for (const m of index.matchAll(/export {([^}]*)} from '\.\/icons\/([\w-]+)\.mjs'/g)) {
  for (const part of m[1].split(',')) fileOf.set(part.trim().split(/\s+as\s+/)[1], m[2]);
}

const esc = (v) => String(v).replace(/&/g, '&amp;').replace(/"/g, '&quot;');
const svg = (node, width, fill = 'none') =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="${fill}" ` +
  `stroke="${width ? '#fff' : 'none'}" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round">` +
  node
    .map(([tag, attrs]) => {
      const a = Object.entries(attrs)
        .filter(([k]) => k !== 'key')
        .map(([k, v]) => `${k}="${esc(v)}"`)
        .join(' ');
      return `<${tag} ${a}/>`;
    })
    .join('') +
  '</svg>\n';

mkdirSync(out, { recursive: true });
writeFileSync(join(out, 'LICENSE'), readFileSync(join(root, 'node_modules/lucide-react/LICENSE')));
let n = 0;
for (const name of [...used].sort()) {
  const file = fileOf.get(name);
  if (!file) {
    console.error(`brak ikony ${name}`);
    process.exitCode = 1;
    continue;
  }
  const { __iconData } = await import(pathToFileURL(join(lucide, 'icons', `${file}.mjs`)).href);
  for (const w of [2, ...(extra[name] ?? [])]) {
    writeFileSync(join(out, w === 2 ? `${file}.svg` : `${file}@${w}.svg`), svg(__iconData.node, w));
    n++;
  }
  if (name in filled) {
    writeFileSync(join(out, `${file}-fill.svg`), svg(__iconData.node, filled[name], '#fff'));
    n++;
  }
}
console.log(`${n} plików w app/ui/icons`);
