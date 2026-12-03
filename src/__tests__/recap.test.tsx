import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

const { periodRange } = await import('../api/recap');
const { RecapView } = await import('../components/RecapView');

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});
afterEach(() => {
  invoke.mockReset();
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
  await act(async () => createRoot(el).render(<RecapView lang="en" onPlay={onPlay} />));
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
});
