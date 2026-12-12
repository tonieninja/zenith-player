import type { Recap } from '../api/recap';
import { FONT, fitLine, loadCardFont, roundRect, wrapText } from '../plugins/shareCard';

export interface RecapCardText {
  title: string;
  minutes: string;
  plays: string;
  artists: string;
  streak: string;
  topArtists: string;
  topTracks: string;
}

const W = 1080;
const H = 1350;
const PAD = 80;

/** Pionowa karta 4:5 do wklejenia w posty; same liczby i nazwy, bez okładek i tekstów piosenek. */
export async function generateRecapCard(
  r: Recap,
  tx: RecapCardText,
  num: (n: number) => string
): Promise<Blob> {
  const names = [...r.topArtists.map((a) => a.name), ...r.topTracks.map((x) => x.title)];
  await loadCardFont(`${tx.title} ${names.join(' ')} ZENITH`);
  const canvas = document.createElement('canvas');
  canvas.width = W;
  canvas.height = H;
  const ctx = canvas.getContext('2d')!;
  const accent =
    getComputedStyle(document.documentElement).getPropertyValue('--accent-base').trim() ||
    '#a78bfa';

  const bg = ctx.createLinearGradient(0, 0, W, H);
  bg.addColorStop(0, '#0d0e14');
  bg.addColorStop(0.55, '#1a1030');
  bg.addColorStop(1, '#0a0b10');
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, W, H);

  ctx.textAlign = 'left';
  ctx.fillStyle = 'rgba(255,255,255,0.4)';
  ctx.font = `800 24px ${FONT}`;
  ctx.fillText('Z E N I T H', PAD, 110);

  ctx.fillStyle = '#ffffff';
  ctx.font = `bold 76px ${FONT}`;
  ctx.fillText(fitLine(ctx, tx.title, W - 2 * PAD), PAD, 210);

  const hero = ctx.createLinearGradient(PAD, 0, W - PAD, 0);
  hero.addColorStop(0, accent);
  hero.addColorStop(1, '#ffffff');
  ctx.fillStyle = hero;
  ctx.font = `800 150px ${FONT}`;
  ctx.fillText(fitLine(ctx, num(r.minutes), W - 2 * PAD), PAD, 380);
  ctx.fillStyle = 'rgba(255,255,255,0.7)';
  ctx.font = `600 36px ${FONT}`;
  ctx.fillText(fitLine(ctx, tx.minutes, W - 2 * PAD), PAD, 440);

  const stats: [number, string][] = [
    [r.plays, tx.plays],
    [r.artists, tx.artists],
    [r.streak, tx.streak],
  ];
  const gap = 20;
  const colW = (W - 2 * PAD - gap * (stats.length - 1)) / stats.length;
  stats.forEach(([v, label], i) => {
    const x = PAD + i * (colW + gap);
    ctx.fillStyle = 'rgba(255,255,255,0.06)';
    roundRect(ctx, x, 490, colW, 150, 20);
    ctx.fill();
    ctx.fillStyle = '#ffffff';
    ctx.font = `bold 52px ${FONT}`;
    ctx.fillText(fitLine(ctx, num(v), colW - 48), x + 24, 554);
    ctx.fillStyle = 'rgba(255,255,255,0.55)';
    ctx.font = `600 22px ${FONT}`;
    // dłuższe etykiety, np. „dni z rzędu, najdłuższa seria”, nie mieszczą się w jednym wierszu kafelka
    wrapText(ctx, label, x + 24, 592, colW - 48, 26, 2);
  });

  const list = (head: string, rows: [string, string?][], top: number) => {
    ctx.fillStyle = 'rgba(255,255,255,0.55)';
    ctx.font = `700 28px ${FONT}`;
    ctx.fillText(fitLine(ctx, head.toUpperCase(), W - 2 * PAD), PAD, top);
    const maxW = W - 2 * PAD - 60;
    rows.slice(0, 5).forEach(([name, by], i) => {
      const y = top + 58 + i * 50;
      ctx.fillStyle = accent;
      ctx.font = `800 34px ${FONT}`;
      ctx.fillText(String(i + 1), PAD, y);
      ctx.fillStyle = '#ffffff';
      ctx.font = `600 34px ${FONT}`;
      const shown = fitLine(ctx, name, by ? maxW * 0.7 : maxW);
      ctx.fillText(shown, PAD + 60, y);
      if (!by) return;
      // wykonawca przygaszony, żeby tytuł czytał się pierwszy
      const used = ctx.measureText(`${shown}  `).width;
      ctx.fillStyle = 'rgba(255,255,255,0.5)';
      ctx.font = `500 30px ${FONT}`;
      ctx.fillText(fitLine(ctx, by, maxW - used), PAD + 60 + used, y);
    });
  };
  list(
    tx.topArtists,
    r.topArtists.map((a) => [a.name]),
    700
  );
  list(
    tx.topTracks,
    r.topTracks.map((x) => [x.title, x.artist]),
    1010
  );

  ctx.fillStyle = 'rgba(255,255,255,0.35)';
  ctx.font = `600 24px ${FONT}`;
  ctx.textAlign = 'right';
  ctx.fillText('zenithplayer.me', W - PAD, H - 40);

  return new Promise((resolve, reject) => {
    canvas.toBlob((b) => (b ? resolve(b) : reject(new Error('blob failed'))), 'image/png');
  });
}
