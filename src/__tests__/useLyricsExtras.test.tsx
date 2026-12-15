import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

import {
  furiganaLyrics,
  romanizeLyrics,
  translateLyrics,
  useLyricsExtras,
  type LineExtras,
} from '../lyrics/extras';

let got: LineExtras[] = [];
const Probe = ({ texts }: { texts: string[] }) => {
  got = useLyricsExtras(texts, 'pl');
  return null;
};
const root = createRoot(document.createElement('div'));
const show = (texts: string[]) => act(async () => root.render(<Probe texts={texts} />));
const asked = (command: string) => invoke.mock.calls.filter((c) => c[0] === command).length;

beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(console, 'error').mockImplementation(() => {});
  invoke.mockReset();
});
afterEach(() => {
  for (const flag of [romanizeLyrics, furiganaLyrics, translateLyrics]) flag.set(false);
  vi.useRealTimers();
});

it('puts each result next to its line and asks once per song', async () => {
  for (const flag of [romanizeLyrics, furiganaLyrics, translateLyrics]) flag.set(true);
  const lines = ['山の歌', 'hello'];
  invoke.mockImplementation(async (command: string) => {
    if (command === 'romanize_lyrics') return ['yama no uta', null];
    if (command === 'translate_lyrics') return [null, 'cześć'];
    return [[['山', 'やま'], ['の', null]], null]; // prettier-ignore
  });
  await show(lines);
  expect(got).toEqual([
    { roman: 'yama no uta', trans: undefined, ruby: [['山', 'やま'], ['の', null]] }, // prettier-ignore
    { roman: undefined, trans: 'cześć', ruby: undefined },
  ]);
  expect(invoke).toHaveBeenCalledWith('translate_lyrics', { lines, to: 'pl' });
  await show(['something else']);
  await show(lines);
  expect(asked('furigana_lyrics')).toBe(1);
  expect(got[1].trans).toBe('cześć');
});

it('tries again a few times after a failure', async () => {
  romanizeLyrics.set(true);
  invoke.mockRejectedValueOnce('offline').mockResolvedValue(['annyeong']);
  await show(['안녕']);
  expect(got).toEqual([]);
  await act(() => vi.advanceTimersByTimeAsync(5000));
  expect(got[0].roman).toBe('annyeong');

  invoke.mockReset().mockRejectedValue('offline');
  await show(['바다']);
  for (let i = 0; i < 10; i++) await act(() => vi.advanceTimersByTimeAsync(5000));
  expect(asked('romanize_lyrics')).toBe(4);
});
