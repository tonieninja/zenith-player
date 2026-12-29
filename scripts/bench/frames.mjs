#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { cpus, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

// cel dla 200 Hz: zgubione klatki w % i praca wątku okna na klatkę w ms; jeszcze niespełniony, więc nie oblewa pomiaru
export const TARGET = { lost: 2, p99: 4 };
// limity, które mają trzymać zawsze: CPU w % jednego rdzenia i pamięć prywatna w MB
// hiddenCpu: w schowanym oknie nic się nie rysuje, ale muzyka gra, a samo dekodowanie i wyjście to ok. 1%
export const LIMITS = { idleCpu: 1, hiddenCpu: 2, playCpu: 4, mb: 60, trayMb: 45 };
const HIDDEN = ['minimized', 'tray'];

const at = (sorted, q) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * q))];

/** Wiersze tabeli z dziennika okna; `mhz` to częstotliwość, w której procesor liczy cykle. */
export function measure(text, mhz) {
  let info;
  let step;
  let second;
  let prev = [];
  let base = 0;
  let acted = false;
  let near = 0;
  let turn = 0;
  let own = false;
  const steps = new Map();
  const late = [];
  const open = (name, start) => {
    const row = steps.get(name) ?? {
      name,
      shown: 0,
      twice: 0,
      lost: 0,
      work: [],
      first: [],
      time: 0,
      cycles: 0,
      mb: 0,
      start: [],
    };
    steps.set(name, row);
    return Object.assign(row, start, { waiting: true });
  };
  for (const line of text.trim().split(/\r?\n/)) {
    const [kind, ...v] = line.split(',');
    if (kind === 'info') {
      const [freq, vblank, dwm, screen] = v.slice(0, 4).map(Number);
      info = {
        freq,
        vblank,
        period: screen ? (freq * 1000) / screen : dwm,
        hz: screen / 1000,
        size: v[4],
      };
      near = vblank;
    } else if (kind === 'screen') {
      // okno na innym ekranie niż ten, którego zegar podaje DWM
      own = true;
      near = info.vblank = Number(v[0]);
    } else if (kind === 'mark') {
      const [t, thread, all, bytes] = v.slice(1).map(Number);
      if (step) {
        step.time += t - step.from;
        step.cycles += all - step.all;
        step.mb = Math.max(step.mb, bytes / 2 ** 20);
      }
      step = second = undefined;
      prev = [];
      if (v[0]) {
        step = open(v[0], { from: t, all });
        base = thread;
      }
    } else if (kind === 'act') {
      base = Number(v[1]);
      acted = true;
    } else if (kind === 'frame' && step) {
      const [t, thread, more, last = info.vblank, begun, painting, window = 0] = v.map(Number);
      const vblank = own ? info.vblank : last;
      // zegar ekranu odbiega od podanej częstotliwości, więc siatka idzie za ostatnim odświeżeniem przed klatką
      turn += Math.round((vblank - near) / info.period);
      near = vblank;
      const slot = turn + Math.floor((t - vblank) / info.period);
      // mini okno rysuje się osobno: przerwa jednego okna nie jest przerwą drugiego
      if (window) second ??= open(`${step.name} (window 2)`, { from: step.from });
      const row = window ? second : step;
      const was = prev[window];
      if (row.waiting) {
        row.first.push(((t - row.from) / info.freq) * 1000);
        row.start.push(thread - base);
        row.waiting = false;
        row.shown++;
      } else {
        // samotna klatka po przerwie niesie też pracę zegarów z tej przerwy; tę widać w CPU
        if (was.more || acted || slot - was.slot <= 2) row.work.push(thread - base);
        // dwie klatki między odświeżeniami: pierwszej nikt nie zobaczy
        if (slot === was.slot) row.twice++;
        else row.shown++;
        const lost = was.more ? Math.max(0, slot - was.slot - 1) : 0;
        row.lost += lost;
        if (lost) {
          const ms = (from, to) => (((to - from) / info.freq) * 1000).toFixed(1);
          const parts = `${ms(was.t, begun)} + ${ms(begun, painting)} + ${ms(painting, t)}`;
          late.push(`${row.name}, ${ms(row.from, t)} ms: ${lost} lost, ${ms(was.t, t)} = ${parts}`);
        }
      }
      base = thread;
      acted = false;
      prev[window] = { t, slot, more };
    }
  }
  const ms = (c) => c / (mhz * 1000);
  const rows = [...steps.values()].map((s) => {
    const work = s.work.map(ms).sort((a, b) => a - b);
    return {
      name: s.name,
      shown: s.shown,
      lost: s.lost,
      lostPct: s.lost ? (100 * s.lost) / (s.lost + s.shown) : 0,
      twice: s.twice,
      p50: work.length ? at(work, 0.5) : 0,
      p99: work.length ? at(work, 0.99) : 0,
      max: work.at(-1) ?? 0,
      start: s.start.length ? Math.max(...s.start.map(ms)) : 0,
      first: s.first.length ? Math.max(...s.first) : 0,
      cpu: s.time ? (100 * ms(s.cycles)) / ((s.time / info.freq) * 1000) : 0,
      mb: s.mb,
    };
  });
  return { info, rows, late };
}

// kilka klatek to wejście widoku, nie ruch
const moves = (r) => r.shown + r.lost >= 20;

/** Etapy z ruchem, które nie mieszczą się w celu. */
export function slow(rows) {
  const late = rows.filter((r) => moves(r) && (r.lostPct > TARGET.lost || r.p99 > TARGET.p99));
  return late.map((r) => `${r.name}: ${r.lostPct.toFixed(1)}% lost, p99 ${r.p99.toFixed(1)} ms`);
}

/** Co jest gorsze niż w starszym pomiarze; zapas to rozrzut między przebiegami na zajętym komputerze. */
export function worse(rows, old) {
  const out = [];
  const check = (r, name, now, was, most) => {
    if (now > most) out.push(`${r.name}: ${name} ${now.toFixed(1)}, was ${was.toFixed(1)}`);
  };
  for (const r of rows) {
    const o = old.find((x) => x.name === r.name);
    if (!o) continue;
    if (moves(r) && moves(o))
      check(r, 'work per frame in ms (p50)', r.p50, o.p50, o.p50 * 1.3 + 0.5);
    check(r, 'work before the first frame in ms', r.start, o.start, o.start * 1.5 + 10);
    check(r, 'memory in MB', r.mb, o.mb, o.mb + 5);
  }
  return out;
}

/** Limity z zapasem na samo CPU: maszyna w chmurze dzieli procesor z innymi, a pamięć ma taką samą. */
export const loose = (slack) => ({
  ...LIMITS,
  idleCpu: LIMITS.idleCpu * slack,
  hiddenCpu: LIMITS.hiddenCpu * slack,
  playCpu: LIMITS.playCpu * slack,
});

/** Przekroczone limity jako zdania; pusta lista to dobry wynik. */
export function broken(rows, limits = LIMITS) {
  const out = [];
  const check = (r, name, value, limit, unit) => {
    if (value > limit)
      out.push(`${r.name}: ${name} ${value.toFixed(1)}${unit}, limit ${limit}${unit}`);
  };
  for (const r of rows) {
    if (r.name === 'home-idle') check(r, 'CPU', r.cpu, limits.idleCpu, '%');
    if (HIDDEN.includes(r.name)) check(r, 'CPU', r.cpu, limits.hiddenCpu, '%');
    if (r.name.endsWith('-playing')) check(r, 'CPU', r.cpu, limits.playCpu, '%');
    check(r, 'memory', r.mb, r.name === 'tray' ? limits.trayMb : limits.mb, ' MB');
  }
  return out;
}

export function table({ info, rows }) {
  const head = [
    'step',
    'frames',
    'lost',
    'lost %',
    'twice',
    'p50 ms',
    'p99 ms',
    'max ms',
    'start ms',
    'first ms',
    'CPU %',
    'MB',
  ];
  const cells = rows.map((r) => [
    r.name,
    r.shown,
    r.lost,
    r.lostPct.toFixed(1),
    r.twice,
    r.p50.toFixed(2),
    r.p99.toFixed(2),
    r.max.toFixed(2),
    r.start.toFixed(1),
    r.first.toFixed(0),
    r.cpu.toFixed(1),
    r.mb.toFixed(1),
  ]);
  const width = head.map((h, i) => Math.max(h.length, ...cells.map((c) => String(c[i]).length)));
  const line = (c) =>
    c.map((v, i) => (i ? String(v).padStart(width[i]) : v.padEnd(width[i]))).join('  ');
  return [`${info.size}, ${info.hz.toFixed(0)} Hz`, line(head), ...cells.map(line)].join('\n');
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Numer procesu okna uruchomionego na ukrytym pulpicie. */
function hidden(exe, env) {
  const script = join(import.meta.dirname, 'start-hidden.ps1');
  const args = ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', script, '-Exe', resolve(exe)];
  const run = spawnSync('powershell', args, { env, encoding: 'utf8' });
  if (run.status) throw new Error(run.stderr);
  return Number(run.stdout.trim().split(' ')[0]);
}

function alive(pid) {
  try {
    return process.kill(pid, 0);
  } catch {
    return false;
  }
}

/** Nowy profil: bazę z tabelami zakłada dopiero sam program. */
async function profile(exe, db) {
  if (existsSync(db)) return;
  const { DatabaseSync } = await import('node:sqlite');
  const pid = hidden(exe, { ...process.env, ZENITH_MUTE: '1', ZENITH_AUDIO_SINK: 'fake' });
  for (let s = 0, ready = false; !ready; s++) {
    if (s > 60 || !alive(pid)) {
      if (alive(pid)) process.kill(pid);
      throw new Error('the first start made no profile');
    }
    await sleep(1000);
    if (!existsSync(db)) continue;
    const d = new DatabaseSync(db, { readOnly: true });
    ready = d.prepare("SELECT 1 FROM sqlite_master WHERE name='local_files'").get();
    d.close();
  }
  await sleep(2000);
  process.kill(pid);
  while (alive(pid)) await sleep(100);
}

/** Kolekcja 9000 z 10 000 utworów w bazie profilu testowego i cichy plik z własnym tekstem. */
async function seed(db) {
  const { DatabaseSync } = await import('node:sqlite');
  const d = new DatabaseSync(db);
  d.exec('BEGIN');
  d.prepare(
    "INSERT OR REPLACE INTO lib_collections(id,name,folder,created_at) VALUES(9000,'10 000','',0)"
  ).run();
  const track = d.prepare(
    'INSERT OR REPLACE INTO lib_tracks(video_id,title,artist,album,duration,cover,added_at,artist_key) VALUES(?,?,?,?,?,NULL,?,?)'
  );
  const item = d.prepare(
    'INSERT OR REPLACE INTO lib_collection_items(collection_id,video_id,pos) VALUES(9000,?,?)'
  );
  for (let i = 0; i < 10_000; i++) {
    const id = `bench${String(i).padStart(6, '0')}`;
    track.run(
      id,
      `Song number ${i}`,
      `Artist ${i % 700}`,
      `Album ${i % 1200}`,
      120 + (i % 240),
      i,
      `artist ${i % 700}`
    );
    item.run(id, i);
  }
  const dir = join(dirname(resolve(db)), 'bench');
  const song = join(dir, 'Bench - Lyrics.wav');
  mkdirSync(dir, { recursive: true });
  const rate = 8000;
  const wav = Buffer.alloc(44 + rate * 90, 128);
  wav.write('RIFF', 0);
  wav.writeUInt32LE(wav.length - 8, 4);
  wav.write('WAVEfmt ', 8);
  // 16 bajtów opisu: PCM, 1 kanał, 8 bitów
  [
    [16, 16],
    [20, 1 + (1 << 16)],
    [24, rate],
    [28, rate],
    [32, 1 + (8 << 16)],
  ].forEach(([at, v]) => wav.writeUInt32LE(v, at));
  wav.write('data', 36);
  wav.writeUInt32LE(rate * 90, 40);
  writeFileSync(song, wav);
  const stamp = (s) =>
    `${String(Math.floor(s / 60)).padStart(2, '0')}:${(s % 60).toFixed(2).padStart(5, '0')}`;
  const lines = Array.from(
    { length: 28 },
    (_, i) => `[${stamp(1 + i * 3)}]Test line number ${i + 1} long enough to be swept`
  );
  writeFileSync(song.replace('.wav', '.lrc'), lines.join('\n'));
  const pref = d.prepare('INSERT OR REPLACE INTO prefs(key,value) VALUES(?,?)');
  pref.run('zenith_local_folders', JSON.stringify([dir]));
  // okno powitalne nad stroną spowalniałoby każdą klatkę
  pref.run('zenith_onboarding_done', '1');
  d.prepare(
    "INSERT OR REPLACE INTO local_files(path,artist,title,duration,mtime,artist_key,title_key) VALUES(?,'Bench','Lyrics',90,?,'bench','lyrics')"
  ).run(song, Math.floor(statSync(song).mtimeMs / 1000));
  d.exec('COMMIT');
  d.close();
}

async function main(args) {
  const files = args.filter((a) => !a.startsWith('--'));
  const get = (key) => args.find((a) => a.startsWith(`--${key}=`))?.slice(key.length + 3);
  const mhz = Number(get('mhz')) || cpus()[0].speed;
  if (!files.length) {
    console.error(
      'usage: frames.mjs <zenith.exe | log.txt> [--db=zenith.db] [--size=1280x800] [--screen2] [--short] [--mhz=3600] [--than=old.txt] [--slack=1] [--lost]'
    );
    return 2;
  }
  let log = files[0];
  if (/\.exe$/i.test(log)) {
    if (get('db')) {
      await profile(files[0], get('db'));
      await seed(get('db'));
    }
    log = get('out') ?? join(tmpdir(), 'zenith-frames.txt');
    rmSync(log, { force: true });
    const env = {
      ...process.env,
      ZENITH_FRAMES: resolve(log),
      ZENITH_MUTE: '1',
      ZENITH_AUDIO_SINK: 'fake',
      ZENITH_VIEW: 'home',
    };
    env.ZENITH_SIZE = get('size') ?? '1280x800';
    if (get('db')) env.ZENITH_FRAMES_SONG = '1';
    if (args.includes('--screen2')) env.ZENITH_SCREEN2 = '1';
    if (args.includes('--short')) env.ZENITH_FRAMES_SHORT = '1';
    const pid = hidden(files[0], env);
    for (let s = 0; alive(pid) && s < 240; s++) await sleep(1000);
    if (alive(pid)) process.kill(pid);
    if (!existsSync(log)) {
      console.error('the window closed without a result');
      return 2;
    }
  }
  const result = measure(readFileSync(log, 'utf8'), mhz);
  process.stdout.write(`${table(result)}\n`);
  const say = (title, list) =>
    list.length && process.stdout.write(`\n${title}:\n${list.join('\n')}\n`);
  const than = get('than')
    ? worse(result.rows, measure(readFileSync(get('than'), 'utf8'), mhz).rows)
    : [];
  const bad = broken(result.rows, loose(Number(get('slack')) || 1));
  if (args.includes('--lost')) say('lost, ms: wait + build + paint', result.late);
  say(`not yet at ${TARGET.p99} ms a frame and ${TARGET.lost}% lost`, slow(result.rows));
  say('worse than before', than);
  say('over the limit', bad);
  return bad.length + than.length ? 1 : 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const failed = (e) => {
    console.error(e.message);
    return 2;
  };
  process.exit(await main(process.argv.slice(2)).catch(failed));
}
