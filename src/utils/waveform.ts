import { storedFlag } from '../lyrics/flag';

export const waveSeek = storedFlag('zenith_wave_seekbar');

/** Maska CSS z poziomów 0..255; słupki rozciągają się na całą szerokość paska. */
export function waveMask(levels: number[]): string {
  const bars = levels
    .map((v, i) => {
      const h = Math.max(1.5, (Math.min(255, Math.max(0, v)) / 255) * 30);
      return `M${i} ${(16 - h / 2).toFixed(1)}h0.7v${h.toFixed(1)}h-0.7z`;
    })
    .join('');
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${levels.length} 32" preserveAspectRatio="none"><path d="${bars}"/></svg>`;
  return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
}
