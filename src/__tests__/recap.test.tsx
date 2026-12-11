import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

const { periodRange, recapBanner, defaultRecapPeriod } = await import('../api/recap');
const { RecapView } = await import('../components/RecapView');
const { RecapBanner } = await import('../components/feed/RecapBanner');

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});
afterEach(() => {
  invoke.mockReset();
  vi.useRealTimers();
  localStorage.clear();
  document.body.innerHTML = '';
});

const RECAP = {
  plays: 12,
  minutes: 1234,
  artists: 3,
  tracks: 5,
  newArtists: 2,
  topArtists: [{ name: 'Band', plays: 9, minutes: 30 }],
  topTracks: [{ id: 'aaaaaaaaaaa', title: 'Hit', artist: 'Band', plays: 7 }],
  hours: Array.from({ length: 24 }, (_, h) => (h === 21 ? 50 : 0)),
  busiestDay: { date: '2026-03-14', minutes: 95 },
  streak: 4,
};

async function mount(onPlay = vi.fn()) {
  const el = document.createElement('div');
  document.body.appendChild(el);
  await act(async () =>
    createRoot(el).render(<RecapView lang="en" authed={false} onPlay={onPlay} />)
  );
  return el;
}

describe('listening recap', () => {
  it('counts years from local midnight on 1 January', () => {
    const now = new Date(2026, 6, 15, 10);
    expect(periodRange('year', now)).toEqual([new Date(2026, 0, 1).getTime(), now.getTime() + 1]);
    expect(periodRange('lastYear', now)).toEqual([
      new Date(2025, 0, 1).getTime(),
      new Date(2026, 0, 1).getTime(),
    ]);
    expect(periodRange('all', now)[0]).toBe(0);
  });

  it('shows tiles, tops and the hour chart, and plays a top song', async () => {
    invoke.mockResolvedValue(RECAP);
    const onPlay = vi.fn();
    const el = await mount(onPlay);
    expect(el.querySelector('.recap-tile-hero .recap-value')?.textContent).toBe('1,234');
    expect(el.textContent).toContain('new artists');
    expect(el.querySelectorAll('.recap-bar')).toHaveLength(24);
    expect(el.querySelector('.recap-bar:nth-child(22)')?.getAttribute('data-tip')).toBe(
      '21:00 · 50 min'
    );
    act(() => el.querySelector<HTMLButtonElement>('.recap-track')!.click());
    expect(onPlay.mock.calls[0][0]).toMatchObject({ id: 'aaaaaaaaaaa', title: 'Hit' });

    invoke.mockResolvedValue({ ...RECAP, plays: 0 });
    await act(async () =>
      [...el.querySelectorAll<HTMLButtonElement>('.mood-chip')]
        .find((b) => b.textContent === 'All time')!
        .click()
    );
    expect(invoke).toHaveBeenLastCalledWith(
      'listening_recap',
      expect.objectContaining({ from: 0 })
    );
    expect(el.textContent).toContain('Nothing played in this period yet.');
  });

  it('offers the year recap in December and January only, for the year that just ended', () => {
    expect(recapBanner(new Date(2026, 11, 11))).toEqual({ period: 'year', year: 2026 });
    expect(recapBanner(new Date(2027, 0, 20))).toEqual({ period: 'lastYear', year: 2026 });
    expect(recapBanner(new Date(2026, 6, 1))).toBeNull();
    expect(defaultRecapPeriod(new Date(2027, 0, 3))).toBe('lastYear');
    expect(defaultRecapPeriod(new Date(2026, 11, 3))).toBe('year');
  });

  it('saves the top songs as a collection without an account', async () => {
    // stary import z Last.fm zostawił odsłuchy bez id; nie mogą trafić do kolekcji
    const withImport = {
      ...RECAP,
      topTracks: [...RECAP.topTracks, { id: '', title: 'Old', artist: 'X', plays: 3 }],
    };
    invoke.mockImplementation(async (cmd: string) =>
      cmd === 'listening_recap' ? withImport : cmd === 'lib_collection_save' ? 7 : undefined
    );
    const el = await mount();
    const save = [...el.querySelectorAll<HTMLButtonElement>('.recap-actions button')].find((b) =>
      b.textContent?.includes('Save top 1')
    )!;
    await act(async () => save.click());
    expect(invoke).toHaveBeenCalledWith('lib_collection_save', {
      id: null,
      name: expect.stringContaining('Zenith top 1'),
      folder: '',
    });
    expect(invoke).toHaveBeenCalledWith(
      'lib_collection_add',
      expect.objectContaining({ id: 7, track: expect.objectContaining({ id: 'aaaaaaaaaaa' }) })
    );
    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'lib_collection_add')).toHaveLength(1);
  });

  it('shows the home banner in December until it is hidden for that year', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date(2026, 11, 11, 12));
    invoke.mockResolvedValue(RECAP);
    const onOpen = vi.fn();
    const el = document.createElement('div');
    document.body.appendChild(el);
    const root = createRoot(el);
    await act(async () => root.render(<RecapBanner lang="en" onOpen={onOpen} />));
    expect(el.textContent).toContain('Your 2026');
    expect(el.textContent).toContain('top artist: Band');
    act(() => el.querySelector<HTMLButtonElement>('.recap-banner-open')!.click());
    expect(onOpen).toHaveBeenCalled();
    act(() => el.querySelector<HTMLButtonElement>('.recap-banner-hide')!.click());
    expect(el.querySelector('.recap-banner')).toBeNull();
    expect(localStorage.getItem('zenith_recap_banner_hidden')).toBe('2026');
    act(() => root.unmount());
  });
});
