import { expect, it, vi } from 'vitest';

const waiting: ((url: string) => void)[] = [];
const invokeMock = vi.fn((..._a: unknown[]) => new Promise((r) => waiting.push(r)));
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invokeMock(...a) }));

import { getAudioStream } from '../api/youtube';

it('an older lookup ending late does not hide the fresh one from the next caller', async () => {
  const id = 'abcdefghijk';
  const old = getAudioStream(id, 'en');
  const fresh = getAudioStream(id, 'en', true);
  waiting[0]('https://old.test/');
  expect(await old).toBe('https://old.test/');
  const next = getAudioStream(id, 'en');
  waiting[1]('https://fresh.test/');
  expect(await Promise.all([fresh, next])).toEqual(['https://fresh.test/', 'https://fresh.test/']);
  expect(invokeMock).toHaveBeenCalledTimes(2);
});
