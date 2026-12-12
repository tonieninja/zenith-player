import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

const at = (h: number, m: number, s: number) => new Date(2026, 0, 1, h, m, s).getTime() / 1000;
const LOGS = [
  { seq: 1, t: at(1, 2, 5), level: 'debug', msg: '[zaudio] download complete' },
  { seq: 2, t: at(1, 2, 6), level: 'info', msg: '[Zenith] innertube VISIONOS ok for abc' },
  { seq: 3, t: at(1, 2, 7), level: 'warn', msg: '[Zenith] upstream route failed' },
  { seq: 4, t: at(1, 2, 8), level: 'error', msg: '[zaudio] deck0 decode failed: eof' },
];
const NATIVE = {
  source: 'stream',
  client: 'WEB_REMIX',
  itag: '251',
  codec: 'opus',
  sampleRate: 48000,
  channels: 2,
  outputRate: 44100,
  bitrateKbps: 141,
  mime: 'audio/webm',
  bufferedSecs: 2.96,
  downloadedPct: 37.4,
  latencyMs: 21.6,
  underruns: 1,
  outputBits: 32,
  outputFloat: true,
  exclusive: false,
  bitPerfect: false,
};

const SYSTEM = {
  version: '4.11.0',
  system: 'Windows 11 (build 26300) x86_64',
  webview: '143.0.1',
  desktop: null,
  formOs: 'Windows 11',
  formInstall: 'Portable exe',
  crashes: [{ seq: 0, t: at(1, 0, 0), level: 'error', msg: '[panic] main: boom' }],
};

const invoke = vi.fn(async (cmd: string, args?: unknown): Promise<unknown> =>
  cmd === 'diag_logs'
    ? LOGS.filter((e) => e.seq > ((args as { after?: number } | undefined)?.after ?? 0))
    : cmd === 'nerd_stats'
      ? NATIVE
      : cmd === 'diag_system'
        ? SYSTEM
        : undefined
);
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...a: unknown[]) => invoke(...(a as [string])),
}));

const { LogsSetting } = await import('../components/LogsSetting');
const { bugUrl, filterLogs, formatLog, reportText } = await import('../utils/report');
const { NerdStats, nerdRows } = await import('../components/player/NerdStats');
const { translations } = await import('../i18n');
type Entry = Parameters<typeof formatLog>[0];

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});
afterEach(() => {
  vi.useRealTimers();
  invoke.mockClear();
  document.body.innerHTML = '';
});

const flush = () => act(async () => {});

describe('logs', () => {
  it('filters by threshold and formats local time', () => {
    const list = LOGS as Entry[];
    expect(filterLogs(list, 'debug')).toHaveLength(4);
    expect(filterLogs(list, 'info').map((e) => e.level)).toEqual(['info', 'warn', 'error']);
    expect(filterLogs(list, 'warn').map((e) => e.level)).toEqual(['warn', 'error']);
    expect(filterLogs(list, 'error').map((e) => e.level)).toEqual(['error']);
    expect(formatLog(list[2])).toBe('2026-01-01 01:02:07 WARN  [Zenith] upstream route failed');
  });

  it('copies the chosen level oldest first and shows the list newest first', async () => {
    const writeText = vi.fn(async (_: string) => undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    localStorage.setItem('zenith_plugins_enabled', '{"lyrics":true,"mini-player":false}');
    const el = document.createElement('div');
    document.body.appendChild(el);
    await act(async () => createRoot(el).render(<LogsSetting lang="en" />));
    const button = (label: string) =>
      [...el.querySelectorAll('button')].find((b) => b.textContent === label)!;

    act(() => el.querySelector<HTMLElement>('.zen-select-trigger')!.click());
    act(() => [...el.querySelectorAll<HTMLElement>('[role="option"]')][2].click());
    act(() => button('Copy anonymized logs').click());
    await flush();
    expect(writeText.mock.calls[0][0]).toBe(
      [
        'Zenith 4.11.0 · Windows 11 (build 26300) x86_64 · Portable exe · WebView 143.0.1',
        'Plugins: lyrics',
        '',
        'Crashes: 1',
        '2026-01-01 01:00:00 ERROR [panic] main: boom',
        '',
        'Log:',
        '2026-01-01 01:02:07 WARN  [Zenith] upstream route failed',
        '2026-01-01 01:02:08 ERROR [zaudio] deck0 decode failed: eof',
      ].join('\n')
    );

    expect(el.querySelector('[role="log"]')).toBeNull();
    act(() => button('Show').click());
    await flush();
    const rows = [...el.querySelectorAll('.diag-log-row')].map((r) => r.className);
    expect(rows).toEqual(['diag-log-row is-error', 'diag-log-row is-warn']);
  });
});

describe('bug report', () => {
  it('keeps the newest lines within the GitHub limit', () => {
    const logs = Array.from({ length: 3000 }, (_, i) => ({
      ...(LOGS[0] as Entry),
      msg: `${i} ${'x'.repeat(60)}`,
    }));
    const text = reportText(SYSTEM as never, logs);
    expect(text.length).toBeLessThanOrEqual(55_000);
    expect(text).toContain('2999 x');
    expect(text).not.toContain(' 0 x');
  });

  it('opens the bug form with the version, system and package filled in', () => {
    const linux = { ...SYSTEM, system: 'Fedora Linux 43 x86_64', desktop: 'KDE, wayland, NVIDIA' };
    const url = new URL(bugUrl(linux as never));
    expect(url.pathname).toBe('/tonieninja/zenith-player/issues/new');
    expect(Object.fromEntries(url.searchParams)).toEqual({
      template: 'bug.yml',
      version: '4.11.0',
      os: 'Windows 11',
      install: 'Portable exe',
      desktop: 'Fedora Linux 43 x86_64, KDE, wayland, NVIDIA',
    });
    expect(new URL(bugUrl(SYSTEM as never)).searchParams.has('desktop')).toBe(false);
  });
});

describe('logs polling', () => {
  it('asks only for lines newer than the last one and keeps the list as it was', async () => {
    vi.useFakeTimers();
    const el = document.createElement('div');
    document.body.appendChild(el);
    await act(async () => createRoot(el).render(<LogsSetting lang="en" />));
    act(() => [...el.querySelectorAll('button')].find((b) => b.textContent === 'Show')!.click());
    await flush();
    const first = el.querySelector('.diag-log-row');
    await act(async () => vi.advanceTimersByTimeAsync(2000));
    expect(invoke).toHaveBeenLastCalledWith('diag_logs', { after: 4 });
    expect(el.querySelectorAll('.diag-log-row')).toHaveLength(4);
    expect(el.querySelector('.diag-log-row')).toBe(first);
  });
});

describe('stats for nerds', () => {
  const t = translations.en;

  it('describes the native engine and falls back for webview audio', () => {
    expect(Object.fromEntries(nerdRows(NATIVE as never, t))).toEqual({
      Source: 'YouTube stream',
      'Innertube client': 'WEB_REMIX',
      itag: '251',
      Codec: 'opus · audio/webm',
      Bitrate: '141 kb/s',
      'Sample rate': '48.0 kHz → 44.1 kHz',
      Output: 'Shared · 32-bit float',
      'Bit-perfect': 'No',
      Channels: '2',
      Buffer: '3.0 s · 37%',
      'Output latency': '22 ms',
      'Buffer underruns': '1',
    });
    const exclusive = { ...NATIVE, outputRate: 48000, outputBits: 24, outputFloat: false };
    const rows = Object.fromEntries(
      nerdRows({ ...exclusive, exclusive: true, bitPerfect: true } as never, t)
    );
    expect([rows['Sample rate'], rows.Output, rows['Bit-perfect']]).toEqual([
      '48.0 kHz',
      'Exclusive · 24-bit',
      'Yes',
    ]);
    expect(nerdRows({ source: 'local' }, t)).toEqual([
      ['Source', 'Local file'],
      ['Innertube client', '—'],
      ['itag', '—'],
    ]);
  });

  it('polls once a second only while open and visible', async () => {
    vi.useFakeTimers();
    const el = document.createElement('div');
    document.body.appendChild(el);
    const root = createRoot(el);
    const src = () => 'http://127.0.0.1:1/zenith/t/abc';
    await act(async () => root.render(<NerdStats lang="en" getSrc={src} onClose={() => {}} />));
    expect(invoke).toHaveBeenCalledWith('nerd_stats', { src: 'http://127.0.0.1:1/zenith/t/abc' });
    await act(async () => vi.advanceTimersByTime(2000));
    expect(invoke).toHaveBeenCalledTimes(3);
    expect(el.textContent).toContain('WEB_REMIX');

    Object.defineProperty(document, 'hidden', { value: true, configurable: true });
    await act(async () => vi.advanceTimersByTime(2000));
    expect(invoke).toHaveBeenCalledTimes(3);
    Object.defineProperty(document, 'hidden', { value: false, configurable: true });

    act(() => root.unmount());
    await act(async () => vi.advanceTimersByTime(3000));
    expect(invoke).toHaveBeenCalledTimes(3);
  });
});
