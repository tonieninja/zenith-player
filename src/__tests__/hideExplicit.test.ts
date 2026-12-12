import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Track } from '../api/youtube';

const emit = vi.fn(async () => undefined);
vi.mock('@tauri-apps/api/event', () => ({ emit }));
const invoke = vi.fn(async (_cmd: string, _args: { songs: Track[] }) => ['radiosong01']);
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
const { checkExplicit, dropExplicit, hideExplicitPlugin, skipIfExplicit } =
  await import('../plugins/hideExplicit');
const { filtersSnapshot, trackFilter } = await import('../plugins/hiddenTracks');
const { ctxTrackAttr, parseCtxTrackAttr } = await import('../utils/tracks');

const song = (id: string, explicit?: boolean): Track => ({
  id,
  type: 'track',
  title: id,
  artist: 'Someone',
  cover: '',
  explicit,
});
const list = [song('clean'), song('rude', true)];
const ids = (l: Track[]) => l.map((t) => t.id);

describe('hiding explicit songs', () => {
  afterEach(() => hideExplicitPlugin.onDisable?.());

  it('drops marked songs from new queues only while the option is on', () => {
    expect(ids(dropExplicit(list))).toEqual(['clean', 'rude']);
    hideExplicitPlugin.onEnable?.();
    expect(ids(dropExplicit(list))).toEqual(['clean']);
  });

  it('drops them from lists on screen', () => {
    const shown = (explicit: boolean) =>
      ids(list.filter(trackFilter(filtersSnapshot(), { block: false, explicit })));
    expect(shown(false)).toEqual(['clean', 'rude']);
    expect(shown(true)).toEqual(['clean']);
  });

  it('skips a marked song that got into the queue some other way, but never endlessly', () => {
    vi.useFakeTimers();
    let n = 0;
    const play = (explicit: boolean, again = 1) => {
      const t = song(`id${++n}`, explicit);
      for (let i = 0; i < again; i++) {
        skipIfExplicit(t);
        vi.runAllTimers();
      }
    };
    play(true);
    expect(emit).not.toHaveBeenCalled();
    hideExplicitPlugin.onEnable?.();
    play(true, 3);
    expect(emit).toHaveBeenCalledTimes(1);
    for (let i = 0; i < 15; i++) play(true);
    expect(emit).toHaveBeenCalledTimes(10);
    play(false);
    play(true);
    expect(emit).toHaveBeenCalledTimes(11);
    vi.useRealTimers();
  });

  it('asks about songs that came without a mark, such as radio', async () => {
    const radio = [song('radiosong01'), song('radiosong02'), song('rudesong001', true)];
    expect(await checkExplicit(radio)).toBe(false);
    expect(invoke).not.toHaveBeenCalled();
    hideExplicitPlugin.onEnable?.();
    expect(await checkExplicit(radio)).toBe(true);
    expect(invoke.mock.calls[0][1].songs.map((s) => s.id)).toEqual(['radiosong01', 'radiosong02']);
    expect(ids(dropExplicit(radio))).toEqual(['radiosong02']);
  });

  it('keeps the mark when a song travels through the right-click menu', () => {
    expect(parseCtxTrackAttr(ctxTrackAttr(song('rudesong001', true)))?.explicit).toBe(true);
    expect(parseCtxTrackAttr(ctxTrackAttr(song('cleansong01')))?.explicit).toBeUndefined();
  });
});
