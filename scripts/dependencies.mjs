// teksty licencji, spis SBOM i znane luki bibliotek: node scripts/dependencies.mjs licenses|native|sbom|audit
import { execSync } from 'node:child_process';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const ROOT = join(import.meta.dirname, '..');
const TARGETS = [
  'x86_64-pc-windows-msvc',
  'aarch64-pc-windows-msvc',
  'i686-pc-windows-msvc',
  'x86_64-unknown-linux-gnu',
  'aarch64-unknown-linux-gnu',
  'x86_64-apple-darwin',
  'aarch64-apple-darwin',
];
const ALLOWED = new Set(
  `MIT MIT-0 Apache-2.0 BSD-2-Clause BSD-3-Clause 0BSD ISC Zlib BSL-1.0 Unlicense CC0-1.0 MPL-2.0
  Unicode-3.0 CDLA-Permissive-2.0 OFL-1.1 LGPL-3.0 LGPL-2.1-or-later GPL-2.0-or-later GPL-3.0-only
  AGPL-3.0-only`.split(/\s+/)
);

const run = (cmd) =>
  execSync(cmd, {
    cwd: ROOT,
    encoding: 'utf8',
    maxBuffer: 1 << 28,
    stdio: ['ignore', 'pipe', 'inherit'],
  });

// bez zależności produkcyjnych pnpm mimo --json pisze zwykłe zdanie
export const licenseList = (out) =>
  Object.values(JSON.parse(out.startsWith('{') ? out : '{}')).flat();

export const spdx = (license) => (license || 'UNKNOWN').replace(/\s*\/\s*/g, ' OR ');

// wystarczy jedna dozwolona gałąź OR, ale w AND muszą być dozwolone wszystkie
export function allowed(license) {
  let e = spdx(license).replace(/ WITH [\w.-]+/g, '');
  const or = (s) =>
    s
      .split(' OR ')
      .some((part) => part.split(' AND ').every((id) => id === '#' || ALLOWED.has(id)));
  while (/\([^()]*\)/.test(e)) e = e.replace(/\(([^()]*)\)/g, (_, s) => (or(s) ? '#' : 'UNKNOWN'));
  return or(e);
}

// QuickJS siedzi w skrzynce rquickjs-sys, więc żadna baza luk nie zna go pod własną nazwą
function quickjs(sysDir) {
  const h = readFileSync(join(sysDir, 'quickjs', 'quickjs.h'), 'utf8');
  return ['MAJOR', 'MINOR', 'PATCH']
    .map((p) => h.match(new RegExp(`define QJS_VERSION_${p}\\s+(\\d+)`))[1])
    .join('.');
}

/** `native`: okno Slinta bez paczek npm, na podany cel albo `all`; inaczej aplikacja z WebView na wszystkie. */
export function libraries(native) {
  const manifest = `${native ? 'app' : 'src-tauri'}/Cargo.toml`;
  const targets = native && native !== 'all' ? [native] : TARGETS;
  const only = targets.length === 1 ? ` --filter-platform ${native}` : '';
  const meta = JSON.parse(
    run(`cargo metadata --format-version 1 --locked --manifest-path ${manifest}${only}`)
  );
  const tree = run(
    `cargo tree --locked --manifest-path ${manifest} -e normal --prefix none --format "{p}" ` +
      targets.map((t) => `--target ${t}`).join(' ')
  );
  const shipped = new Set(
    tree.split('\n').map((l) => l.split(' ').slice(0, 2).join('@').replace('@v', '@'))
  );
  const crates = meta.packages
    .filter((p) => p.id !== meta.resolve.root && !p.name.startsWith('zenith-'))
    .map((p) => ({
      ecosystem: 'crates.io',
      name: p.name,
      version: p.version,
      // webpki ma licencję tylko w pliku
      license: spdx(p.license ?? { webpki: 'ISC' }[p.name]),
      by: p.authors.join(', '),
      url: p.repository ?? p.homepage ?? `https://crates.io/crates/${p.name}`,
      dir: dirname(p.manifest_path),
      shipped: shipped.has(`${p.name}@${p.version}`),
      vendored: p.source === null,
    }));
  const npm = (flags) => licenseList(run(`pnpm licenses list ${flags} --json`));
  const prod = new Set(native ? [] : npm('--prod').flatMap((p) => p.paths));
  const js = (native ? [] : npm('')).flatMap((p) =>
    p.paths.map((dir, i) => ({
      ecosystem: 'npm',
      name: p.name,
      version: p.versions[i],
      license: spdx(p.license),
      by: p.author ?? '',
      url: p.homepage ?? `https://www.npmjs.com/package/${p.name}`,
      dir,
      shipped: prod.has(dir),
      vendored: false,
    }))
  );
  const sys = crates.filter((c) => c.name === 'rquickjs-sys');
  const engines = sys.map((c) => ({
    ...c,
    ecosystem: 'github',
    name: 'quickjs-ng/quickjs',
    version: quickjs(c.dir),
    license: 'MIT',
    url: 'https://github.com/quickjs-ng/quickjs',
  }));
  // faad2 to kod C skopiowany w całości, więc spis skrzynek o nim nie wie; wersję zna build.rs
  const faad2 = {
    ecosystem: 'github',
    name: 'knik0/faad2',
    version: readFileSync('src-tauri/build.rs', 'utf8').match(/"\\"([\d.]+)\\""/)[1],
    license: 'GPL-2.0-or-later',
    by: 'M. Bakker, Nero AG',
    url: 'https://github.com/knik0/faad2',
    dir: 'src-tauri/vendor/faad2',
    shipped: true,
    vendored: false,
  };
  return [...crates, ...js, ...engines, faad2].sort(
    (a, b) => a.name.localeCompare(b.name, 'en') || a.version.localeCompare(b.version, 'en')
  );
}

const isLicense = (name) =>
  /^(licen[cs]e|copying|notice|unlicense|copyright)/i.test(name) &&
  !/\.(rs|c|h|js|ts|json|py|toml|html|yml)$/i.test(name);

export function licenseTexts(libs = libraries()) {
  const used = libs.filter((l) => l.shipped);
  const texts = new Map();
  for (const l of used)
    for (const f of readdirSync(l.dir, { recursive: true, withFileTypes: true })) {
      if (!f.isFile() || !isLicense(f.name)) continue;
      const text = readFileSync(join(f.parentPath, f.name), 'utf8').replace(/\r/g, '').trim();
      const key = text.replace(/\s+/g, ' ');
      if (key.length < 40) continue;
      const entry = texts.get(key) ?? { text, names: new Set() };
      texts.set(key, { ...entry, names: entry.names.add(`${l.name} ${l.version}`) });
    }
  const list = used.map((l) =>
    [`${l.name} ${l.version}`, l.license, l.by.replace(/ ?<[^>]*>/g, ''), l.url]
      .filter(Boolean)
      .join(' | ')
  );
  const full = [...texts.values()].map((t) => `${[...t.names].join(', ')}\n\n${t.text}`);
  return [`Libraries in Zenith: ${used.length}`, list.join('\n'), ...full];
}

const purl = (l) => {
  const type = { 'crates.io': 'cargo', npm: 'npm', github: 'github' }[l.ecosystem];
  return `pkg:${type}/${l.name.replace('@', '%40')}@${l.version}`;
};

export function sbom(libs, version, now = new Date()) {
  const unique = [...new Map(libs.filter((l) => l.shipped).map((l) => [purl(l), l]))];
  return {
    bomFormat: 'CycloneDX',
    specVersion: '1.6',
    version: 1,
    metadata: {
      timestamp: now.toISOString(),
      component: {
        type: 'application',
        'bom-ref': 'zenith',
        name: 'Zenith',
        version,
        licenses: [{ expression: 'AGPL-3.0-only' }],
      },
    },
    components: unique.map(([ref, l]) => ({
      type: 'library',
      'bom-ref': ref,
      name: l.name,
      version: l.version,
      licenses: [{ expression: l.license }],
      purl: ref,
      externalReferences: [{ type: 'website', url: l.url }],
      ...(l.vendored && { pedigree: { notes: `changed copy in src-tauri/vendor/${l.name}` } }),
    })),
  };
}

const get = async (url, init) => {
  const r = await fetch(url, { signal: AbortSignal.timeout(30_000), ...init });
  if (!r.ok) throw new Error(`${r.status} ${url}`);
  return r;
};

async function advisories(libs) {
  const found = new Map();
  const known = libs.filter((l) => l.ecosystem !== 'github');
  for (let i = 0; i < known.length; i += 500) {
    const part = known.slice(i, i + 500);
    const queries = part.map((l) => ({
      package: { ecosystem: l.ecosystem, name: l.name },
      version: l.version,
    }));
    const body = JSON.stringify({ queries });
    const { results } = await (
      await get('https://api.osv.dev/v1/querybatch', { method: 'POST', body })
    ).json();
    for (const [j, { vulns = [] }] of results.entries())
      for (const { id } of vulns) found.set(id, [...(found.get(id) ?? []), part[j]]);
  }
  return Promise.all(
    [...found].map(async ([id, hit]) => ({
      ...(await (await get(`https://api.osv.dev/v1/vulns/${id}`)).json()),
      hit,
    }))
  );
}

// wszystkie z songbirda 0.6.1 (głos Discorda), od którego nie ma nowszej wersji; po jego aktualizacji sprawdzić znowu
const HARMLESS = {
  'RUSTSEC-2026-0293': 'ringbuf 0.4.8', // w kolejce są bajty, a one nie mają Drop, który mógłby spanikować
  'RUSTSEC-2026-0620': 'curve25519-dalek 4.1.3', // tylko z AVX-512, którego nie włączamy
  'RUSTSEC-2026-0387': 'crypto-bigint 0.5.5', // czas działań na kluczach jednej rozmowy, mierzalny lokalnie
  'RUSTSEC-2026-0207': 'libcrux-sha3 0.0.8', // SHAKE ma tylko ML-KEM, a DAVE używa P-256
  'RUSTSEC-2026-0208': 'libcrux-sha3 0.0.8',
  'RUSTSEC-2026-0212': 'libcrux-secrets 0.0.5',
  // librespot: XML o koncie czyta osobny proces, a stary TLS działa tylko za proxy, gdzie go nie włączamy
  'RUSTSEC-2026-0194': 'quick-xml 0.38.4',
  'RUSTSEC-2026-0195': 'quick-xml 0.38.4',
  'GHSA-h2v8-394m-p7vv': 'rustls 0.22.4',
  'RUSTSEC-2026-0346': 'rustls 0.22.4',
  'RUSTSEC-2026-0349': 'rustls 0.22.4',
  'RUSTSEC-2026-0049': 'rustls-webpki 0.102.8',
  'RUSTSEC-2026-0098': 'rustls-webpki 0.102.8',
  'RUSTSEC-2026-0099': 'rustls-webpki 0.102.8',
  'RUSTSEC-2026-0104': 'rustls-webpki 0.102.8',
  'RUSTSEC-2026-0382': 'rustls-webpki 0.102.8',
  'RUSTSEC-2023-0071': 'rsa 0.9.10', // librespot sprawdza nim tylko podpis serwera, kluczem publicznym
};

// ta sama luka bywa w bazie dwa razy; wpis RUSTSEC mówi dodatkowo, czy to tylko uwaga (np. porzucona biblioteka)
export function sortOut(found) {
  const ids = new Set(found.map((v) => v.id));
  const out = { bad: [], notes: [] };
  for (const v of found) {
    if (
      !v.id.startsWith('RUSTSEC') &&
      v.aliases?.some((a) => a.startsWith('RUSTSEC') && ids.has(a))
    )
      continue;
    const note = v.affected?.some((a) => a.database_specific?.informational);
    for (const l of v.hit)
      (l.shipped && !note && HARMLESS[v.id] !== `${l.name} ${l.version}`
        ? out.bad
        : out.notes
      ).push(`${l.name} ${l.version}: ${v.id} ${v.summary}`);
  }
  return out;
}

const line = (v) => (v.startsWith('0.') ? v.split('.').slice(0, 2).join('.') : v.split('.')[0]);
const newer = (a, b) => a.localeCompare(b, 'en', { numeric: true }) > 0;

// kopii w vendor/ i QuickJS nie podpowie nic innego; z nowej linii wry nie skorzystamy przed Tauri, więc tylko ta sama
async function outdated(libs) {
  const out = [];
  for (const l of libs.filter((x) => x.vendored && x.shipped && x.ecosystem === 'crates.io')) {
    const n = l.name;
    const path = n.length === 3 ? `3/${n[0]}/${n}` : `${n.slice(0, 2)}/${n.slice(2, 4)}/${n}`;
    const rows = (await (await get(`https://index.crates.io/${path}`)).text()).trim().split('\n');
    const last = rows
      .map((r) => JSON.parse(r))
      .filter((r) => !r.yanked && !r.vers.includes('-') && line(r.vers) === line(l.version))
      .reduce((a, r) => (newer(r.vers, a) ? r.vers : a), l.version);
    if (last !== l.version) out.push(`vendor/${n} is ${l.version}, crates.io has ${last}`);
  }
  const headers = process.env.GH_TOKEN ? { authorization: `Bearer ${process.env.GH_TOKEN}` } : {};
  for (const l of libs.filter((x) => x.ecosystem === 'github' && x.shipped)) {
    const rel = await get(`https://api.github.com/repos/${l.name}/releases/latest`, { headers });
    const tag = (await rel.json()).tag_name.replace(/^v/, '');
    if (newer(tag, l.version)) out.push(`${l.name} is ${l.version}, newest is ${tag}`);
  }
  return out;
}

async function audit() {
  // wydajemy okno, więc przy tej samej bibliotece liczy się, czy wchodzi do niego
  const all = [...libraries(), ...libraries('all')];
  const libs = [...new Map(all.map((l) => [purl(l), l])).values()];
  const { bad, notes } = sortOut(await advisories(libs));
  for (const l of libs)
    if (l.shipped && !allowed(l.license)) bad.push(`${l.name} ${l.version}: license ${l.license}`);
  // brak odpowiedzi crates.io albo GitHuba nie może schować znalezionych luk
  notes.push(...(await outdated(libs).catch((e) => [`newer versions not checked: ${e.message}`])));
  const lines = [
    ...notes.map((n) => `::warning::${n}`),
    ...bad.map((b) => `::error::${b}`),
    `${libs.length} libraries, ${bad.length} to fix, ${notes.length} to know about`,
  ];
  process.stdout.write(`${lines.join('\n')}\n`);
  process.exitCode = bad.length ? 1 : 0;
}

if (process.argv[1] === import.meta.filename) {
  const what = process.argv[2];
  if (what === 'audit') await audit();
  else if (what === 'licenses')
    process.stdout.write(licenseTexts().join(`\n\n${'='.repeat(80)}\n\n`));
  else if (what === 'native') {
    const [target, out] = process.argv.slice(3);
    writeFileSync(out, licenseTexts(libraries(target)).join(`\n\n${'='.repeat(80)}\n\n`));
  } else if (what === 'sbom') {
    const { version } = JSON.parse(readFileSync(join(ROOT, 'package.json'), 'utf8'));
    process.stdout.write(JSON.stringify(sbom(libraries('all'), version), null, 1));
  } else throw new Error('licenses, native, sbom or audit');
}
