import { expect, it, vi } from 'vitest';

const waiting: ((url: string) => void)[] = [];
const invokeMock = vi.fn((..._a: unknown[]) => new Promise((r) => waiting.push(r)));
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invokeMock(...a) }));

import { getAudioStream } from '../api/youtube';

it('an older lookup ending late does not hide the fresh one from the next caller', async () => {
  const id = 'abcdefghijk';
  const old = getAudioStream({ id });
  const fresh = getAudioStream({ id }, true);
  waiting[0]('https://old.test/');
  expect(await old).toBe('https://old.test/');
  const next = getAudioStream({ id });
  waiting[1]('https://fresh.test/');
  expect(await Promise.all([fresh, next])).toEqual(['https://fresh.test/', 'https://fresh.test/']);
  expect(invokeMock).toHaveBeenCalledTimes(2);
});

it('sends the title along, so a file from the library wins over the stream', () => {
  void getAudioStream({ id: 'bbbbbbbbbbb', title: 'Song', artist: 'Band', durationSec: 61 });
  expect(invokeMock).toHaveBeenLastCalledWith('track_stream_url', {
    videoId: 'bbbbbbbbbbb',
    track: { title: 'Song', artist: 'Band', duration: 61, upload: false },
    fresh: null,
  });
  // plik wgrany na konto musi dać znać, że gość go nie odtworzy
  void getAudioStream({ id: 'ccccccccccc', title: 'Mine', upload: '' });
  expect(invokeMock.mock.lastCall![1]).toMatchObject({ track: { upload: true } });
});
