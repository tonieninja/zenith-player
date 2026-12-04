import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { X } from 'lucide-react';
import { translations, type Language } from '../../i18n';

export type NerdData = {
  source: 'stream' | 'local' | 'other';
  client?: string | null;
  itag?: string | null;
  codec?: string | null;
  sampleRate?: number | null;
  channels?: number | null;
  outputRate?: number;
  bitrateKbps?: number | null;
  mime?: string;
  bufferedSecs?: number;
  downloadedPct?: number | null;
  latencyMs?: number;
  underruns?: number;
  outputBits?: number;
  outputFloat?: boolean;
  exclusive?: boolean;
  bitPerfect?: boolean;
};

type Strings = (typeof translations)['en'];
const DASH = '—';
export const khz = (hz: number) => `${(hz / 1000).toFixed(1)} kHz`;

function outputMode(s: NerdData, t: Strings): string {
  const mode = s.exclusive ? t.nerdExclusive : t.nerdShared;
  if (!s.outputBits) return mode;
  const bits = (s.outputFloat ? t.nerdBitsFloat : t.nerdBits).replace('{n}', String(s.outputBits));
  return `${mode} · ${bits}`;
}

// pola silnika przychodzą tylko z natywnego dźwięku; w WebView zostaje źródło, klient i itag
export function nerdRows(s: NerdData, t: Strings): [string, string][] {
  const rows: [string, string][] = [
    [
      t.nerdSource,
      s.source === 'stream' ? t.nerdSourceStream : s.source === 'local' ? t.nerdSourceLocal : DASH,
    ],
    [t.nerdClient, s.client || DASH],
    ['itag', s.itag || DASH],
  ];
  const out = s.outputRate;
  if (out === undefined) return rows;
  const sr = s.sampleRate;
  return [
    ...rows,
    [t.nerdCodec, [s.codec, s.mime].filter(Boolean).join(' · ') || DASH],
    [t.nerdBitrate, s.bitrateKbps ? `${s.bitrateKbps} kb/s` : DASH],
    [t.nerdSampleRate, !sr ? DASH : sr === out ? khz(sr) : `${khz(sr)} → ${khz(out)}`],
    [t.nerdOutput, outputMode(s, t)],
    [t.nerdBitPerfect, s.bitPerfect ? t.nerdYes : t.nerdNo],
    [t.nerdChannels, s.channels ? String(s.channels) : DASH],
    [
      t.nerdBuffer,
      `${(s.bufferedSecs ?? 0).toFixed(1)} s` +
        (s.downloadedPct != null ? ` · ${Math.round(s.downloadedPct)}%` : ''),
    ],
    [t.nerdLatency, s.latencyMs ? `${Math.round(s.latencyMs)} ms` : DASH],
    [t.nerdUnderruns, String(s.underruns ?? 0)],
  ];
}

export function NerdStats({
  lang,
  getSrc,
  onClose,
}: {
  lang: Language;
  getSrc: () => string;
  onClose: () => void;
}) {
  const t = translations[lang];
  const [s, setS] = useState<NerdData | null>(null);

  useEffect(() => {
    let alive = true;
    const tick = () => {
      // okno w zasobniku albo zminimalizowane nie musi co sekundę pytać silnika
      if (document.hidden) return;
      void invoke<NerdData>('nerd_stats', { src: getSrc() }).then(
        (v) => alive && setS(v),
        () => undefined
      );
    };
    tick();
    const id = window.setInterval(tick, 1000);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, [getSrc]);

  return (
    <section className="nerd-stats" aria-label={t.nerdStats} data-testid="nerd-stats">
      <header>
        <strong title={t.nerdStatsHint}>{t.nerdStats}</strong>
        <button type="button" aria-label={t.winClose} title={t.winClose} onClick={onClose}>
          <X size={14} />
        </button>
      </header>
      {s && (
        <dl>
          {nerdRows(s, t).map(([k, v]) => (
            <div key={k}>
              <dt>{k}</dt>
              <dd>{v}</dd>
            </div>
          ))}
        </dl>
      )}
      {s && s.outputRate === undefined && <p>{t.nerdWebview}</p>}
    </section>
  );
}
