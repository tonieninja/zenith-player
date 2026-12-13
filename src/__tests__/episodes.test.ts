// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: async () => undefined }));

import { setPrivate } from '../plugins/privateSession';
import { episodeStart, isEpisode, minutesLeft, rememberEpisode, showOf } from '../utils/episodes';
import { playLogSwitch, playLogTick } from '../utils/playLog';
import { ctxTrackAttr, hasCollectionPage, parseCtxTrackAttr } from '../utils/tracks';

const episode = (id: string) => ({
  id,
  type: 'track' as const,
  title: id,
  artist: 'Show',
  cover: '',
  show: 'MPSPx',
});
const saved = () => Object.keys(JSON.parse(localStorage.getItem('zenith_episodes') || '{}'));

beforeEach(() => void vi.useFakeTimers());
afterEach(() => {
  playLogSwitch(null);
  setPrivate(false);
  vi.useRealTimers();
});

it('comes back to the second where the episode stopped', () => {
  const e = episode('aaaaaaaaaaa');
  playLogSwitch(e);
  for (const at of [0, 4, 600, 601, 606]) playLogTick(e.id, at, true, 3600);
  expect(episodeStart(e)).toBe(606);
  expect(minutesLeft(e.id)).toBe(50);
  // 20 s to dopiero początek, a w ostatniej minucie odcinek jest już przesłuchany
  playLogTick(e.id, 20, true, 3600);
  expect([episodeStart(e), minutesLeft(e.id)]).toEqual([0, null]);
  playLogTick(e.id, 3545, true, 3600);
  expect([episodeStart(e), minutesLeft(e.id)]).toEqual([0, 0]);
});

it('songs, unknown lengths and the private session leave nothing behind', () => {
  const before = saved();
  playLogSwitch({ ...episode('song0000000'), show: undefined });
  playLogTick('song0000000', 100, true, 3600);
  playLogSwitch(episode('nolength000'));
  playLogTick('nolength000', 100);
  setPrivate(true);
  playLogSwitch(episode('private0000'));
  playLogTick('private0000', 100, true, 3600);
  expect(saved()).toEqual(before);
});

it('knows an episode again when the list it came from has no show', () => {
  rememberEpisode(episode('bbbbbbbbbbb'));
  const bare = { id: 'bbbbbbbbbbb' };
  expect([isEpisode(bare), showOf(bare), episodeStart(bare)]).toEqual([true, 'MPSPx', 0]);
  expect(isEpisode({ id: 'never000000' })).toBe(false);
  expect(isEpisode(null)).toBe(false);
});

it('keeps the 300 episodes heard last', () => {
  for (let i = 0; i < 305; i++) rememberEpisode(episode(`e${i}`), 100, 3600);
  rememberEpisode(episode('e5'), 200, 3600);
  rememberEpisode(episode('e305'), 100, 3600);
  expect(saved()).toHaveLength(300);
  expect([isEpisode({ id: 'e5' }), isEpisode({ id: 'e6' })]).toEqual([true, false]);
});

it('the row menu and the click know an episode and the new episodes list', () => {
  expect(parseCtxTrackAttr(ctxTrackAttr(episode('ccccccccccc')))?.show).toBe('MPSPx');
  expect(['VLRDPN', 'VLRDPNxyz', 'RDAMVMx', 'VLSE'].map(hasCollectionPage)).toEqual([
    true,
    false,
    false,
    true,
  ]);
});
