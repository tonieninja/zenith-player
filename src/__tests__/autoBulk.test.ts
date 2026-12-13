import { beforeEach, expect, it, vi } from 'vitest';
import type { Track } from '../api/youtube';

const song = (c: string) =>
  ({ id: c.repeat(11), type: 'track', title: c, artist: 'a', cover: '' }) as Track;
let got = '';
const release: (() => void)[] = [];
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: { meta: { title: string } }) => {
    if (cmd !== 'downloads_add') return Promise.resolve([]);
    got += args?.meta.title;
    return new Promise<void>((ok) => release.push(ok));
  },
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: () => Promise.resolve(() => undefined) }));

import { downloadAll, stopAutoBulk } from '../plugins/offlineDownloads';

const settle = () => new Promise((r) => setTimeout(r));
async function finishAll(job: Promise<unknown>) {
  let done = false;
  void job.then(() => (done = true));
  while (!done) {
    release.shift()?.();
    await settle();
  }
}

beforeEach(() => {
  got = '';
});

it('an album picked by hand goes before songs that download by themselves', async () => {
  const job = downloadAll('auto', ['a', 'b', 'c'].map(song), true);
  await settle();
  await downloadAll('album', ['x', 'y'].map(song));
  stopAutoBulk();
  await finishAll(job);
  expect(got).toBe('axybc');
});

it('turning the option off stops the rest', async () => {
  const job = downloadAll('auto', ['a', 'b', 'c'].map(song), true);
  await settle();
  stopAutoBulk();
  await finishAll(job);
  expect(got).toBe('a');
});
