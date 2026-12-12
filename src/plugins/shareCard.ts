import { invoke } from '@tauri-apps/api/core';
import { cachedCoverUrl } from '../utils/covers';
import { NowPlayingInfo } from './types';

// Outfit z @font-face w lyricsTypography.css; brakujące znaki canvas bierze z kolejnych fontów
export const FONT = 'Outfit, "Segoe UI", system-ui, sans-serif';

// canvas nie czeka na @font-face, więc bez tego pierwsza karta wyszłaby fontem zastępczym
export async function loadCardFont(text: string): Promise<void> {
  try {
    await Promise.race([
      document.fonts.load('700 52px Outfit', text),
      new Promise((r) => setTimeout(r, 1500)),
    ]);
  } catch {
    /* bez Outfit karta rysuje się fontem systemowym z FONT */
  }
}

export const CARD = 1080;
// pas fali w pikselach karty; poza nim klatki GIF-a są identyczne, więc plik niesie tylko ten pas
const WAVE = { y: 850, h: 120, bars: 60 };
export const FRAMES = 24;
const GIF_SIDE = 540;
export const FRAME_MS = 80;
export const QUOTE_MAX = 140;

export type ShareCard = {
  info: NowPlayingInfo;
  cover: HTMLImageElement | null;
  quote: string;
};

/** Cała karta poza falą, jako osobny obraz: każda klatka zaczyna od jego kopii. */
export function drawCardBase({ info, cover, quote }: ShareCard): HTMLCanvasElement {
  const W = CARD;
  const canvas = document.createElement('canvas');
  canvas.width = W;
  canvas.height = W;
  const ctx = canvas.getContext('2d')!;

  const grad = ctx.createLinearGradient(0, 0, W, W);
  grad.addColorStop(0, '#0d0e14');
  grad.addColorStop(0.5, '#1a1030');
  grad.addColorStop(1, '#0a0b10');
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, W, W);

  const said = quote.trim();
  const size = said ? 360 : 480;
  const x = (W - size) / 2;
  const y = said ? 90 : 140;
  // WebKit nie ma ctx.filter: bez rozmycia zostałby ostry pasek okładki zamiast poświaty
  if (cover && 'filter' in ctx) {
    ctx.save();
    ctx.globalAlpha = 0.35;
    ctx.filter = 'blur(60px)';
    ctx.drawImage(cover, x + 40, y - 20, size - 80, size - 80);
    ctx.restore();
  }
  roundRect(ctx, x, y, size, size, 28);
  if (cover) {
    ctx.save();
    ctx.clip();
    // miniatura filmu ma 16:9, więc na kwadratową okładkę idzie jej środek
    const side = Math.min(cover.naturalWidth, cover.naturalHeight);
    const [left, top] = [(cover.naturalWidth - side) / 2, (cover.naturalHeight - side) / 2];
    ctx.drawImage(cover, left, top, side, side, x, y, size, size);
    ctx.restore();
    ctx.strokeStyle = 'rgba(255,255,255,0.15)';
    ctx.lineWidth = 2;
    ctx.stroke();
  } else {
    ctx.fillStyle = 'rgba(255,255,255,0.06)';
    ctx.fill();
  }

  ctx.fillStyle = '#ffffff';
  ctx.font = `bold 52px ${FONT}`;
  ctx.textAlign = 'center';
  // najwyżej dwa wiersze tytułu i wykonawca pod ostatnim, żeby nic nie wchodziło na falę
  const titleEnd = wrapText(ctx, info.title, W / 2, y + size + 80, W - 120, 60, said ? 1 : 2);
  ctx.fillStyle = 'rgba(255,255,255,0.55)';
  ctx.font = `600 32px ${FONT}`;
  ctx.fillText(fitLine(ctx, info.artist, W - 160), W / 2, titleEnd + 54);
  if (said) {
    ctx.fillStyle = 'rgba(255,255,255,0.9)';
    ctx.font = `500 36px ${FONT}`;
    wrapText(ctx, said, W / 2, titleEnd + 136, W - 200, 48, 3);
  }

  ctx.fillStyle = 'rgba(255,255,255,0.35)';
  ctx.font = `800 22px ${FONT}`;
  ctx.fillText('Z E N I T H', W / 2, W - 60);
  return canvas;
}

/** Wysokości słupków 0–1; ten sam utwór ma zawsze tę samą falę, a faza 1 wraca dokładnie do 0. */
export function waveLevels(id: string, phase: number): number[] {
  let seed = 7;
  for (const c of id) seed = (seed * 31 + c.codePointAt(0)!) >>> 0;
  const random = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 2 ** 32;
  };
  return Array.from({ length: WAVE.bars }, () => {
    const [base, shift, beats] = [random(), random(), 1 + Math.floor(random() * 3)];
    const swing = Math.sin(2 * Math.PI * (beats * phase + shift));
    return 0.1 + (0.25 + 0.75 * base) * (0.6 + 0.3 * swing);
  });
}

export function drawCardFrame(
  ctx: CanvasRenderingContext2D,
  base: HTMLCanvasElement,
  { info }: ShareCard,
  phase: number
) {
  ctx.drawImage(base, 0, 0);
  const [left, width] = [80, CARD - 160];
  const step = width / WAVE.bars;
  const played = info.duration > 0 ? info.position / info.duration : 0;
  const accent = getComputedStyle(document.documentElement)
    .getPropertyValue('--accent-base')
    .trim();
  const fill = ctx.createLinearGradient(left, 0, left + width, 0);
  fill.addColorStop(0, accent || '#a78bfa');
  fill.addColorStop(1, '#fff');
  waveLevels(info.id, phase).forEach((level, i) => {
    const h = Math.max(8, level * WAVE.h);
    ctx.fillStyle = (i + 0.5) / WAVE.bars <= played ? fill : 'rgba(255,255,255,0.16)';
    roundRect(ctx, left + i * step + step * 0.2, WAVE.y + (WAVE.h - h) / 2, step * 0.6, h, 4);
    ctx.fill();
  });
}

export async function loadCover(url?: string): Promise<HTMLImageElement | null> {
  if (!url) return null;
  const img = new Image();
  img.crossOrigin = 'anonymous';
  await new Promise((done) => {
    img.onload = img.onerror = done;
    img.src = cachedCoverUrl(url, 544);
  });
  // drawImage rzuca wyjątek na uszkodzonym obrazku, wtedy karta wychodzi bez okładki
  return img.naturalWidth ? img : null;
}

function paint(card: ShareCard) {
  const base = drawCardBase(card);
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = CARD;
  const ctx = canvas.getContext('2d')!;
  return { canvas, frame: (phase: number) => drawCardFrame(ctx, base, card, phase) };
}

export function cardPng(card: ShareCard): Promise<Blob> {
  const { canvas, frame } = paint(card);
  frame(0);
  return new Promise((resolve, reject) => {
    canvas.toBlob((b) => (b ? resolve(b) : reject(new Error('blob failed'))), 'image/png');
  });
}

function save(card: ShareCard, body: Uint8Array, shape: Record<string, string>) {
  const { artist, title } = card.info;
  const head = new URLSearchParams({ name: `${artist} - ${title}`, ...shape });
  return invoke<string>('save_share_card', body, { headers: { card: head.toString() } });
}

export async function saveCardPng(card: ShareCard): Promise<string> {
  const png = await cardPng(card);
  return save(card, new Uint8Array(await png.arrayBuffer()), { kind: 'png' });
}

export async function saveCardGif(card: ShareCard): Promise<string> {
  const { canvas, frame } = paint(card);
  const small = document.createElement('canvas');
  small.width = small.height = GIF_SIDE;
  const ctx = small.getContext('2d', { willReadFrequently: true })!;
  ctx.imageSmoothingQuality = 'high';
  const scale = GIF_SIDE / CARD;
  const [y, band] = [WAVE.y * scale, WAVE.h * scale];
  const whole = GIF_SIDE * GIF_SIDE * 4;
  const part = GIF_SIDE * band * 4;
  const body = new Uint8Array(whole + (FRAMES - 1) * part);
  for (let i = 0; i < FRAMES; i++) {
    frame(i / FRAMES);
    ctx.drawImage(canvas, 0, 0, GIF_SIDE, GIF_SIDE);
    const [top, rows, at] = i ? [y, band, whole + (i - 1) * part] : [0, GIF_SIDE, 0];
    body.set(ctx.getImageData(0, top, GIF_SIDE, rows).data, at);
  }
  const shape = { w: GIF_SIDE, h: GIF_SIDE, y, band, delay: FRAME_MS / 10 };
  const text = Object.entries(shape).map(([k, v]) => [k, String(v)]);
  return save(card, body, { kind: 'gif', ...Object.fromEntries(text) });
}

export function roundRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number
) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.lineTo(x + w - r, y);
  ctx.quadraticCurveTo(x + w, y, x + w, y + r);
  ctx.lineTo(x + w, y + h - r);
  ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
  ctx.lineTo(x + r, y + h);
  ctx.quadraticCurveTo(x, y + h, x, y + h - r);
  ctx.lineTo(x, y + r);
  ctx.quadraticCurveTo(x, y, x + r, y);
  ctx.closePath();
}

type TextCtx = Pick<CanvasRenderingContext2D, 'measureText' | 'fillText'>;

/** Najwyżej maxLines wierszy, nadmiar kończy wielokropek; zwraca linię bazową ostatniego wiersza. */
export function wrapText(
  ctx: TextCtx,
  text: string,
  x: number,
  y: number,
  maxW: number,
  lineH: number,
  maxLines: number
): number {
  const lines: string[] = [];
  let line = '';
  for (const word of text.trim().split(/\s+/)) {
    const test = line ? `${line} ${word}` : word;
    if (ctx.measureText(test).width > maxW && line) {
      lines.push(line);
      line = word;
    } else {
      line = test;
    }
  }
  lines.push(line);
  const shown = lines.slice(0, maxLines);
  shown[shown.length - 1] = lines.slice(shown.length - 1).join(' ');
  shown.forEach((l, i) => ctx.fillText(fitLine(ctx, l, maxW), x, y + i * lineH));
  return y + (shown.length - 1) * lineH;
}

export function fitLine(ctx: TextCtx, text: string, maxW: number): string {
  if (ctx.measureText(text).width <= maxW) return text;
  let cut = text;
  while (cut && ctx.measureText(`${cut}…`).width > maxW) cut = cut.slice(0, -1);
  return `${cut.trimEnd()}…`;
}

export async function copyPngToClipboard(blob: Blob): Promise<boolean> {
  // schowek webview odmawia, gdy okno nie ma fokusu albo minął gest, Tauri pisze do systemu bez tych warunków
  try {
    const { writeImage } = await import('@tauri-apps/plugin-clipboard-manager');
    await writeImage(new Uint8Array(await blob.arrayBuffer()));
    return true;
  } catch {
    try {
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })]);
      return true;
    } catch {
      return false;
    }
  }
}
