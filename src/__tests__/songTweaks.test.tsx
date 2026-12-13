import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeEach, expect, it, vi } from 'vitest';

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn(async () => undefined) }));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

import type { Track } from '../api/youtube';
import { getSongTweak, parseClock, saveSongTweak } from '../audio/songTweaks';
import { SongTweakDialog } from '../components/SongTweakDialog';

beforeEach(() => {
  localStorage.clear();
  invoke.mockClear();
});

it('reads the time the way people write it', () => {
  expect(['1:05', '1:02:05', '90', '7,5', ' '].map(parseClock)).toEqual([65, 3725, 90, 7.5, null]);
  expect(['1:', 'abc', '1:2:3:4', '-5'].every((x) => Number.isNaN(parseClock(x)))).toBe(true);
});

it('keeps only what differs from the song itself and tells the engine', () => {
  saveSongTweak('a', { from: 12, to: 0, db: -3 });
  saveSongTweak('b', { db: 2 });
  expect(getSongTweak('a')).toEqual({ from: 12, db: -3 });
  saveSongTweak('b', { from: 0, to: 0, db: 0 });
  expect(getSongTweak('b')).toEqual({});
  expect(invoke).toHaveBeenLastCalledWith('zaudio_song_tweaks', {
    songs: { a: { from: 12, db: -3 } },
  });
  localStorage.setItem('zenith_song_tweaks', '[1]');
  expect(getSongTweak('a')).toEqual({});
});

it('takes the current position and refuses an end before the start', () => {
  const root = document.createElement('div');
  document.body.append(root);
  const onClose = vi.fn();
  const track: Track = {
    id: 'a',
    type: 'track',
    title: 'T',
    artist: 'A',
    cover: '',
    durationSec: 200,
  };
  act(() =>
    createRoot(root).render(
      <SongTweakDialog lang="en" track={track} now={() => 61.4} onClose={onClose} />
    )
  );
  const box = document.querySelector<HTMLElement>('[data-testid="song-tweak"]')!;
  const [from, to] = box.querySelectorAll<HTMLInputElement>('input[type="text"]');
  const save = box.querySelector<HTMLButtonElement>('button[type="submit"]')!;
  const type = (el: HTMLInputElement, v: string) =>
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(el, v);
      el.dispatchEvent(new Event('input', { bubbles: true }));
    });
  act(() => (from.nextElementSibling as HTMLElement).click());
  expect(from.value).toBe('1:01');
  type(to, '0:30');
  expect(save.disabled).toBe(true);
  type(to, '2:00');
  act(() => save.click());
  expect(getSongTweak('a')).toEqual({ from: 61, to: 120 });
  expect(onClose).toHaveBeenCalledOnce();
});
