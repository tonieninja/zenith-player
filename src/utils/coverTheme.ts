import { tintWindow } from './appearance';
import { cachedCoverUrl } from './covers';

function rgbToHex(r: number, g: number, b: number) {
  return `#${[r, g, b].map((v) => Math.max(0, Math.min(255, v)).toString(16).padStart(2, '0')).join('')}`;
}

function mix(a: number, b: number, t: number) {
  return Math.round(a + (b - a) * t);
}

const COVER_VARS = [
  '--cover-accent',
  '--cover-accent-2',
  '--cover-glow',
  '--theme-mesh-1',
  '--theme-mesh-2',
];

let themeJob = 0;

/** Bez kolorów z okładki wracają te z motywu albo z ustawień użytkownika. */
export function resetCoverTheme() {
  // okładka, która doczyta się po wyłączeniu poświaty, nie może jej z powrotem nałożyć
  themeJob += 1;
  const root = document.documentElement;
  for (const name of COVER_VARS) root.style.removeProperty(name);
  root.classList.remove('has-cover-theme');
  ambient(null);
  tintWindow(null);
}

function ambient(color: string | null) {
  const app = document.querySelector<HTMLElement>('.zenith-app');
  if (color) app?.style.setProperty('--ambient-color', color);
  else app?.style.removeProperty('--ambient-color');
}

type Rgb = [number, number, number];

// dioda pada świeci tylko nasyconym kolorem, więc odcień zostaje, a nasycenie min. 0.8 i pełna jasność
export function vividColor([r, g, b]: Rgb): Rgb | null {
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  if (max === 0 || (max - min) / max < 0.08) return null;
  const d = max - min;
  const h = max === r ? ((g - b) / d + 6) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  const s = Math.max((max - min) / max, 0.8);
  const x = 1 - Math.abs((h % 2) - 1);
  const [cr, cg, cb] = [
    [1, x, 0],
    [x, 1, 0],
    [0, 1, x],
    [0, x, 1],
    [x, 0, 1],
    [1, 0, x],
  ][Math.floor(h) % 6]!;
  return [cr!, cg!, cb!].map((c) => Math.round(255 * (1 - s + s * c))) as Rgb;
}

/** Piksele pomniejszonej okładki; null, gdy się nie wczytała albo przeglądarka nie daje ich odczytać. */
function coverPixels(coverUrl: string): Promise<Uint8ClampedArray | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = 'anonymous';
    img.referrerPolicy = 'no-referrer';
    img.onload = () => {
      try {
        const size = 32;
        const canvas = document.createElement('canvas');
        canvas.width = size;
        canvas.height = size;
        const ctx = canvas.getContext('2d', { willReadFrequently: true });
        ctx?.drawImage(img, 0, 0, size, size);
        resolve(ctx?.getImageData(0, 0, size, size).data ?? null);
      } catch {
        resolve(null);
      }
    };
    img.onerror = () => resolve(null);
    // lokalne proxy okładek zawsze daje nagłówek CORS, bez niego canvas bywa zablokowany
    img.src = cachedCoverUrl(coverUrl, 120);
  });
}

const HUES = 12;

/** Najmocniejszy kolor okładki; średnia z całości robiła z czerwieni i zieleni brąz. */
export function mainColor(data: ArrayLike<number>): Rgb | null {
  const bins = Array.from({ length: HUES }, () => [0, 0, 0, 0]);
  for (let i = 0; i < data.length; i += 4) {
    const [r, g, b] = [data[i]!, data[i + 1]!, data[i + 2]!];
    const max = Math.max(r, g, b);
    const d = max - Math.min(r, g, b);
    if (data[i + 3]! < 40 || max < 40 || !d) continue;
    const h = max === r ? ((g - b) / d + 6) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
    const w = (d / max) ** 2;
    const bin = bins[Math.round((h / 6) * HUES) % HUES]!;
    [r, g, b, 1].forEach((v, k) => (bin[k]! += v * w));
  }
  // barwa z granicy dwóch przedziałów dzieli się między nie, więc liczą się też sąsiedzi
  const wide = bins.map((bin, i) =>
    bin.map((v, k) => v + bins[(i + 1) % HUES]![k]! + bins[(i + HUES - 1) % HUES]![k]!)
  );
  const best = wide.reduce((a, b) => (b[3]! > a[3]! ? b : a));
  // pojedyncze kolorowe piksele szarej okładki to szum kompresji
  if (best[3]! < data.length / 4 / 100) return null;
  return [0, 1, 2].map((k) => Math.round(best[k]! / best[3]!)) as Rgb;
}

function averageOf(data: ArrayLike<number> | null): Rgb | null {
  if (!data) return null;
  const sum = [0, 0, 0];
  let n = 0;
  for (let i = 0; i < data.length; i += 4) {
    const lum = 0.2126 * data[i]! + 0.7152 * data[i + 1]! + 0.0722 * data[i + 2]!;
    if (data[i + 3]! < 40 || lum < 24 || lum > 230) continue;
    for (let k = 0; k < 3; k += 1) sum[k]! += data[i + k]!;
    n += 1;
  }
  // szary akcent wygląda jak wyłączony, więc jest rozjaśniony
  return n ? (sum.map((v) => mix(v / n, 255, 0.5)) as Rgb) : null;
}

export async function coverLedColor(coverUrl: string): Promise<Rgb | null> {
  const data = await coverPixels(coverUrl);
  const color = data && mainColor(data);
  return color && vividColor(color);
}

/** Kolory z okładki na akcentach; `glow` to poświata w tle, a `tint` barwi też powierzchnie okna. */
export async function applyCoverTheme(
  coverUrl: string | undefined | null,
  { glow, tint }: { glow: boolean; tint: boolean }
) {
  if (!coverUrl) return resetCoverTheme();
  const job = ++themeJob;
  const data = await coverPixels(coverUrl);
  if (job !== themeJob) return;
  const main = data && mainColor(data);
  const vivid = main && vividColor(main);
  // sam kolor z ciemnej okładki jest na akcencie brudny, więc idzie do połowy w stronę czystej barwy
  const color =
    main && vivid ? (main.map((v, i) => mix(v, vivid[i]!, 0.5)) as Rgb) : averageOf(data);
  // sama czerń albo biel nie daje akcentu, a zostawienie poprzedniego pokazywałoby kolor innej okładki
  if (!color) return resetCoverTheme();
  const [r, g, b] = color;
  const values = [
    rgbToHex(mix(r, 255, 0.15), mix(g, 255, 0.12), mix(b, 255, 0.1)),
    rgbToHex(mix(r, 0, 0.25), mix(g, 0, 0.25), mix(b, 0, 0.25)),
    `rgba(${r}, ${g}, ${b}, 0.32)`,
    glow ? `rgba(${r}, ${g}, ${b}, 0.24)` : 'transparent',
    glow
      ? `rgba(${mix(r, 255, 0.3)}, ${mix(g, 255, 0.3)}, ${mix(b, 255, 0.3)}, 0.12)`
      : 'transparent',
  ];
  const root = document.documentElement;
  COVER_VARS.forEach((name, i) => root.style.setProperty(name, values[i]!));
  root.classList.add('has-cover-theme');
  ambient(glow ? `rgb(${r}, ${g}, ${b})` : null);
  tintWindow(tint ? rgbToHex(r, g, b) : null);
}
