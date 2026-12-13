// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn(async (cmd: string) => {
  if (cmd === 'downloads_list') return [];
  if (cmd === 'downloads_add')
    return {
      id: 't1',
      title: 'A',
      artist: 'B',
      album: '',
      cover: '',
      duration: 1,
      size: 10,
      savedAt: 1,
    };
  if (cmd === 'downloads_delete') return undefined;
  if (cmd === 'downloads_clear') return 2;
  return null;
});
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...a: unknown[]) => invoke(...(a as [string])),
}));
vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(async () => {}),
  emitTo: vi.fn(async () => {}),
  listen: vi.fn(async () => () => {}),
}));

import type { Track } from '../api/youtube';
import { ALL_PLUGINS, pluginManager } from '../plugins';
import { errorText, translations } from '../i18n';
import { setupKeyboardShortcuts, registerKeyboardHandler } from '../plugins/keyboardShortcuts';
import { getRememberLogin, setRememberLogin } from '../api/youtube';
import { loadPersistedQueue, savePersistedQueue } from '../plugins/queuePersist';
import {
  formatBytes,
  entryToTrack,
  downloadLyrics,
  downloadTags,
  downloadTrack,
  getDownloadLimitGb,
  nearDownloadLimit,
  setDownloadLimitGb,
} from '../plugins/offlineDownloads';
import {
  GAPLESS_BLEND_SECS,
  gaplessAlbums,
  isAlbumCollectionId,
  otherAlbum,
  planAutoTransition,
} from '../plugins/crossfade';
import {
  BASS_BOOST_BANDS,
  EQ_LABELS,
  EQ_MAX_DB,
  EQ_MIN_DB,
  EQ_PRESETS,
  EQ_FREQS,
  EQ_PRESET_BASS,
  fromLegacyBands,
  getEqBands,
} from '../plugins/equalizer';
import {
  acceleratorFromEvent,
  DEFAULT_HOTKEYS,
  getHotkeyBindings,
  HOTKEY_BINDINGS_KEY,
  linuxHotkeysOptOut,
  prettyAccelerator,
} from '../plugins/globalHotkeys';
import { getRemotePairMode, setRemotePairMode } from '../plugins/remoteControl';
import { normGainDb, WebFx } from '../audio/webFx';
import { queryWords, searchText, textMatches } from '../utils/settingsSearch';
import { LIBRARY_CATEGORIES } from '../constants/library';

const track = (id: string) => ({
  id,
  type: 'track' as const,
  title: `T${id}`,
  artist: 'A',
  cover: '',
});

const ev = (key: string, code: string, m: Partial<Record<string, boolean>> = {}) => ({
  key,
  code,
  ctrlKey: !!m.ctrl,
  altKey: !!m.alt,
  shiftKey: !!m.shift,
  metaKey: !!m.meta,
});

beforeEach(() => {
  localStorage.clear();
  pluginManager.reloadFromStorage();
});

describe('plugin manager', () => {
  it('has unique ids and enable/disable persists', () => {
    const ids = ALL_PLUGINS.map((p) => p.id);
    expect(new Set(ids).size).toBe(ids.length);
    expect(ids.length).toBeGreaterThan(20);
    for (const p of ALL_PLUGINS) {
      pluginManager.setEnabled(p.id, true);
      expect(pluginManager.isEnabled(p.id), p.id).toBe(true);
      pluginManager.setEnabled(p.id, false);
      expect(pluginManager.isEnabled(p.id), p.id).toBe(!!p.always);
    }
    const raw = JSON.parse(localStorage.getItem('zenith_plugins_enabled') || '{}');
    expect(Object.keys(raw).length).toBeGreaterThan(10);
  });

  it('turns a plugin on even when localStorage refuses the write', () => {
    const id = ALL_PLUGINS.find((p) => !p.always && !p.defaultEnabled)!.id;
    const set = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('full', 'QuotaExceededError');
    });
    try {
      expect(() => pluginManager.setEnabled(id, true)).not.toThrow();
      expect(pluginManager.isEnabled(id)).toBe(true);
    } finally {
      set.mockRestore();
    }
  });

  it('starts with defaults when the saved plugin map is null', () => {
    localStorage.setItem('zenith_plugins_enabled', 'null');
    expect(() => pluginManager.reloadFromStorage()).not.toThrow();
    const p = ALL_PLUGINS[0];
    expect(pluginManager.isEnabled(p.id)).toBe(p.defaultEnabled);
  });
});

describe('keyboard shortcuts', () => {
  it('does not steal clipboard combos', () => {
    expect(
      acceleratorFromEvent({
        key: 'v',
        code: 'KeyV',
        ctrlKey: true,
        altKey: false,
        shiftKey: false,
        metaKey: false,
      })
    ).toBeNull();
    const seen: string[] = [];
    registerKeyboardHandler((a) => seen.push(a));
    const stop = setupKeyboardShortcuts(true);
    const ev = new KeyboardEvent('keydown', {
      key: 'v',
      code: 'KeyV',
      ctrlKey: true,
      bubbles: true,
    });
    window.dispatchEvent(ev);
    expect(seen).toEqual([]);
    const space = new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true });
    window.dispatchEvent(space);
    expect(seen).toContain('toggle-play');
    stop();
  });

  it('plain arrows scroll lists; tracks and volume need Ctrl, Alt goes back and forward', () => {
    const seen: string[] = [];
    registerKeyboardHandler((a) => seen.push(a));
    const stop = setupKeyboardShortcuts(true);
    const press = (code: string, mods: KeyboardEventInit = {}) => {
      const e = new KeyboardEvent('keydown', { code, bubbles: true, cancelable: true, ...mods });
      window.dispatchEvent(e);
      return e.defaultPrevented;
    };
    expect([press('ArrowUp'), press('ArrowDown'), press('ArrowLeft'), press('ArrowRight')]).toEqual(
      [false, false, false, false]
    );
    press('ArrowRight', { ctrlKey: true });
    press('ArrowLeft', { metaKey: true });
    press('ArrowUp', { ctrlKey: true });
    press('ArrowDown', { ctrlKey: true });
    press('ArrowLeft', { altKey: true });
    press('ArrowRight', { altKey: true });
    press('ArrowRight', { shiftKey: true });
    press('ArrowRight', { ctrlKey: true, altKey: true });
    expect(seen).toEqual([
      'next',
      'prev',
      'volume-up',
      'volume-down',
      'nav-back',
      'nav-forward',
      'seek-forward',
    ]);
    stop();
  });
});

describe('saved settings', () => {
  it('remember-login and queue survive a reload', () => {
    setRememberLogin(false);
    expect(getRememberLogin()).toBe(false);
    setRememberLogin(true);
    expect(getRememberLogin()).toBe(true);
    savePersistedQueue([track('1'), track('2')], 1, 'home', 9, false);
    const q = loadPersistedQueue()!;
    expect(q.index).toBe(1);
    expect(q.queue.map((t) => t.id)).toEqual(['1', '2']);
    expect(q.progress).toBe(9);
  });

  it('library categories used by the Library view exist', () => {
    expect(LIBRARY_CATEGORIES.length).toBeGreaterThan(4);
    const ids = LIBRARY_CATEGORIES.map((c) => c.id);
    expect(ids).toEqual(expect.arrayContaining(['landing', 'playlists', 'songs', 'albums']));
  });

  it('equalizer and gapless settings persist', () => {
    gaplessAlbums.set(false);
    expect(gaplessAlbums.get()).toBe(false);
    gaplessAlbums.set(true);
    expect(gaplessAlbums.get()).toBe(true);
    expect(
      planAutoTransition({
        crossfadeOn: true,
        crossfadeSecs: 6,
        gapless: false,
        remaining: 5,
      })
    ).toEqual({
      at: 5,
      fade: 5,
    });
    expect(getEqBands()).toHaveLength(15);
    expect(EQ_PRESETS.flat).toHaveLength(15);
  });
});

describe('equalizer', () => {
  it('is 15-band ISO and bass boost comes from the shelf, not sub bands', () => {
    expect([...EQ_FREQS]).toEqual([
      25, 40, 63, 100, 160, 250, 400, 630, 1000, 1600, 2500, 4000, 6300, 10000, 16000,
    ]);
    expect(EQ_LABELS[8]).toBe('1k');
    expect(EQ_LABELS[9]).toBe('1.6k');
    expect(BASS_BOOST_BANDS.slice(0, 5)).toEqual([0, 0, 0, 0, 0]);
    expect(EQ_PRESET_BASS.bass).toBe(9);
  });
  it('migrates saved 10-band curves', () => {
    localStorage.setItem('zenith_eq_bands', JSON.stringify([1, 1, 1, 1, 1, 1, 1, 1, 1, 1]));
    localStorage.setItem('zenith_eq_preset', 'custom');
    expect(getEqBands()).toEqual(EQ_FREQS.map(() => 1));
    localStorage.setItem('zenith_eq_preset', 'bass');
    expect(getEqBands()).toEqual([...BASS_BOOST_BANDS]);
    expect(fromLegacyBands([0, 0, 0, 0, 0, 0, 0, 0, 0, 0])).toHaveLength(15);
  });
  it('preset reads the single constant and stays in range', () => {
    expect(EQ_PRESETS.bass).toEqual([...BASS_BOOST_BANDS]);
    expect(BASS_BOOST_BANDS).toHaveLength(EQ_LABELS.length);
    for (const g of BASS_BOOST_BANDS) {
      expect(g).toBeGreaterThanOrEqual(EQ_MIN_DB);
      expect(g).toBeLessThanOrEqual(EQ_MAX_DB);
    }
  });
});

describe('crossfade planner', () => {
  it('treats radio queued after an album as another album', () => {
    const a = { album: 'You Suffer', albumId: 'MPREb_1' };
    expect(otherAlbum(a, { album: 'You Suffer', albumId: 'MPREb_1' })).toBe(false);
    expect(otherAlbum(a, { album: 'FUTURE PAST', albumId: 'MPREb_2' })).toBe(true);
    expect(otherAlbum(a, { album: 'FUTURE PAST' })).toBe(true);
    expect(otherAlbum(a, {})).toBe(false);
    expect(otherAlbum(undefined, a)).toBe(false);
  });

  const base = { crossfadeOn: true, crossfadeSecs: 6, gapless: false };
  it('crossfades singles near the end', () => {
    expect(planAutoTransition({ ...base, remaining: 10 })).toBeNull();
    expect(planAutoTransition({ ...base, remaining: 5 })).toEqual({ at: 5, fade: 5 });
    expect(planAutoTransition({ ...base, remaining: 0.2 })).toBeNull();
  });
  it('gapless hands off at the very end, even with crossfade off', () => {
    const a = { ...base, gapless: true, crossfadeOn: false };
    expect(planAutoTransition({ ...a, remaining: 5 })).toBeNull();
    expect(planAutoTransition({ ...a, remaining: 0.4 })).toEqual({
      at: 0.4,
      fade: GAPLESS_BLEND_SECS,
    });
  });
  it('gapless off falls back to crossfade', () => {
    expect(planAutoTransition({ ...base, remaining: 4 })).toEqual({
      at: 4,
      fade: 4,
    });
  });
  it('recognises album ids', () => {
    expect(isAlbumCollectionId('MPREb_abc')).toBe(true);
    expect(isAlbumCollectionId('VLOLAK5uy_x')).toBe(true);
    expect(isAlbumCollectionId('PL123')).toBe(false);
    expect(isAlbumCollectionId(null)).toBe(false);
  });
  it('setting defaults on and persists', () => {
    expect(gaplessAlbums.get()).toBe(true);
    gaplessAlbums.set(false);
    expect(gaplessAlbums.get()).toBe(false);
  });
});

describe('global hotkeys', () => {
  it('builds accelerators from key events', () => {
    expect(acceleratorFromEvent(ev('p', 'KeyP', { ctrl: true, shift: true }))).toBe(
      'Ctrl+Shift+KeyP'
    );
    expect(acceleratorFromEvent(ev(' ', 'Space', { ctrl: true, alt: true }))).toBe(
      'Ctrl+Alt+Space'
    );
    expect(acceleratorFromEvent(ev('F9', 'F9'))).toBe('F9');
    expect(acceleratorFromEvent(ev('a', 'KeyA'))).toBeNull();
    expect(acceleratorFromEvent(ev('Control', 'ControlLeft', { ctrl: true }))).toBeNull();
  });
  it('pretty prints', () => {
    expect(prettyAccelerator('Ctrl+Alt+ArrowRight')).toBe('Ctrl + Alt + →');
    expect(prettyAccelerator('Ctrl+KeyP')).toBe('Ctrl + P');
  });
  it('merges stored bindings over defaults', () => {
    expect(getHotkeyBindings()).toEqual(DEFAULT_HOTKEYS);
    localStorage.setItem(HOTKEY_BINDINGS_KEY, JSON.stringify({ next: 'F10', junk: 'x' }));
    const b = getHotkeyBindings();
    expect(b.next).toBe('F10');
    expect(b.prev).toBe(DEFAULT_HOTKEYS.prev);
    expect('junk' in b).toBe(false);
  });
  it('keeps the macOS input source shortcut free', async () => {
    expect(DEFAULT_HOTKEYS['toggle-play']).toBe('Ctrl+Alt+Space');
    vi.resetModules();
    const ua = vi.spyOn(navigator, 'userAgent', 'get');
    ua.mockReturnValue('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15');
    const mac = await import('../plugins/globalHotkeys');
    ua.mockRestore();
    expect(mac.DEFAULT_HOTKEYS['toggle-play']).toBe('Ctrl+Alt+Super+Space');
  });
  it('turns hotkeys off once for Linux users without their own combos', () => {
    const linux = 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15';
    expect(linuxHotkeysOptOut('Mozilla/5.0 (Windows NT 10.0; Win64; x64)')).toBe(false);
    expect(linuxHotkeysOptOut('Mozilla/5.0 (Linux; Android 14)')).toBe(false);
    expect(linuxHotkeysOptOut(linux)).toBe(true);
    expect(linuxHotkeysOptOut(linux)).toBe(false);
    localStorage.clear();
    localStorage.setItem(HOTKEY_BINDINGS_KEY, JSON.stringify({ next: 'F10' }));
    expect(linuxHotkeysOptOut(linux)).toBe(false);
  });
});

describe('offline downloads', () => {
  it('formats sizes', () => {
    expect(formatBytes(500)).toBe('500 B');
    expect(formatBytes(3 * 1024 * 1024)).toBe('3.0 MB');
  });
  it('maps an entry to a playable track', () => {
    const t = entryToTrack({
      id: 'abcdefghijk',
      title: 'Song',
      artist: 'Band',
      album: '',
      cover: 'c',
      duration: 1,
      size: 1,
      savedAt: 1,
    });
    expect(t).toMatchObject({ id: 'abcdefghijk', type: 'track', title: 'Song' });
  });
  it('asks Rust for lyrics only when tags and lyrics are both on', async () => {
    const t = { id: 'abcdefghijk', type: 'track', title: 'Song', artist: 'Band' } as Track;
    const sent = async () => {
      invoke.mockClear();
      await downloadTrack(t, 200);
      return (invoke.mock.calls[0] as unknown as [string, { tags: boolean; lyrics: unknown }])[1];
    };
    downloadTags.set(false);
    expect(await sent()).toMatchObject({ tags: false, lyrics: null });
    downloadTags.set(true);
    expect((await sent()).lyrics).toMatchObject({ lang: expect.any(String), smart: true });
    downloadLyrics.set(false);
    expect(await sent()).toMatchObject({ tags: true, lyrics: null });
    downloadTags.set(false);
    downloadLyrics.set(true);
  });
  it('sends the size limit in bytes and warns from 90% of it', async () => {
    const t = { id: 'abcdefghijk', type: 'track', title: 'Song', artist: 'Band' } as Track;
    const limit = async () => {
      invoke.mockClear();
      await downloadTrack(t, 200);
      return (invoke.mock.calls[0] as unknown as [string, { limit: number | null }])[1].limit;
    };
    expect(await limit()).toBeNull();
    setDownloadLimitGb(2);
    expect(await limit()).toBe(2 * 1024 ** 3);
    localStorage.setItem('zenith_download_limit_gb', '3');
    expect(getDownloadLimitGb()).toBe(0);
    setDownloadLimitGb(0);
    expect(nearDownloadLimit(0.89 * 1024 ** 3, 1)).toBe(false);
    expect(nearDownloadLimit(0.9 * 1024 ** 3, 1)).toBe(true);
    expect(nearDownloadLimit(10 * 1024 ** 3, 0)).toBe(false);
    expect(errorText(translations.en, 'downloads limit reached')).toBe(
      translations.en.errDownloadsLimit
    );
  });
});

describe('remote pairing', () => {
  it('is on for a fresh profile and remembers an explicit off', () => {
    localStorage.removeItem('zenith_remote_pair');
    expect(getRemotePairMode()).toBe(true);
    setRemotePairMode(false);
    expect(getRemotePairMode()).toBe(false);
    setRemotePairMode(true);
    expect(getRemotePairMode()).toBe(true);
  });
});

describe('loudness normalization', () => {
  it('stops measuring on pause, so the 400 ms timer does not tick while nothing plays', () => {
    vi.useFakeTimers();
    const el = { paused: false, readyState: 4, muted: false, volume: 0 } as HTMLAudioElement;
    const fx = new WebFx([el], () => {}) as unknown as {
      ctx: object;
      norm: boolean;
      decks: { el: HTMLAudioElement; timer: number; n: number }[];
      startMeasure(d: unknown): void;
    };
    fx.ctx = {};
    fx.norm = true;
    fx.decks = [{ el, timer: 0, n: 0 }];
    fx.startMeasure(fx.decks[0]);
    vi.advanceTimersByTime(400);
    expect(fx.decks[0].timer).not.toBe(0);
    (el as { paused: boolean }).paused = true;
    vi.advanceTimersByTime(400);
    expect(fx.decks[0].timer).toBe(0);
    expect(vi.getTimerCount()).toBe(0);
    vi.useRealTimers();
  });

  it('needs a few blocks, only cuts, never boosts, and caps the cut', () => {
    expect(normGainDb(1, 2)).toBeNull();
    expect(normGainDb(5 * 1e-3, 5)).toBe(0);
    expect(normGainDb(5 * 1, 5)).toBe(-10);
    // głośny poziom podbija ciche utwory, ale dopiero po pełnym pomiarze
    expect(normGainDb(5 * 1e-3, 5, 'loud')).toBe(1.5);
    expect(normGainDb(30 * 1e-3, 30, 'loud')).toBe(9);
    expect(normGainDb(30 * 1e-2, 30, 'quiet')).toBeCloseTo(-1);
  });
});

const names = ['A-B loop', 'Loop a section of the track', 'Pętla A-B', 'Pętla fragmentu utworu'];

const matches = (texts: string[], query: string) =>
  textMatches(searchText(texts), queryWords(query));

describe('settings search', () => {
  it('treats spaces and hyphens as the same', () => {
    expect(matches(names, 'ab loop')).toBe(true);
    expect(matches(names, 'a-b loop')).toBe(true);
    expect(matches(names, 'loop')).toBe(true);
    expect(matches(names, 'petla')).toBe(true);
  });

  it('finds Polish names typed without Polish letters', () => {
    expect(matches(['Wyłącznik czasowy'], 'wylacznik')).toBe(true);
    expect(matches(['Normalizacja głośności'], 'GŁOŚNOŚĆ')).toBe(true);
  });

  it('does not match an unrelated query', () => {
    expect(matches(names, 'equalizer')).toBe(false);
    // krótkie słowo tylko od początku, inaczej „api” trafia w „rapid”
    expect(matches(['Rapid start'], 'api')).toBe(false);
    expect(matches(['Crossfade'], 'fade')).toBe(true);
  });
});
