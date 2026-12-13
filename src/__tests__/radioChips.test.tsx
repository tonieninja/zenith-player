import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

const invokeMock = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: unknown) => invokeMock(cmd, args),
}));
vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(async () => {}),
  emitTo: vi.fn(async () => {}),
  listen: vi.fn(async () => () => {}),
}));

const { getRadioChips, getRadioTracks } = await import('../api/youtube');
const { RadioChips } = await import('../components/queue/RadioChips');
const { QueueDrawer } = await import('../components/queue/QueueDrawer');
const { translations } = await import('../i18n');
const { replaceUpcoming } = await import('../utils/playback');

const chip = (label: string, playlistId: string, selected = false) => ({
  label,
  playlistId,
  params: `P_${label}`,
  selected,
});
const chips = [
  chip('All', 'RDAMVM5NV6Rdv1a3I', true),
  chip('Popular', 'RDATpYv5NV6Rdv1a3I'),
  chip('Discover', 'RDATdYv5NV6Rdv1a3I'),
  chip('Deep cuts', 'RDATcYv5NV6Rdv1a3I'),
];
const track = (id: string) => ({ id, type: 'track', title: id, artist: 'A', cover: '' });
const queueArgs = (call: number) => invokeMock.mock.calls[call][1];

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});
beforeEach(() => invokeMock.mockReset());

describe('radio from the next endpoint', () => {
  it('asks for the radio with the queue playlist and returns its chips', async () => {
    invokeMock.mockResolvedValueOnce({ tracks: [], chips });
    expect(await getRadioChips('5NV6Rdv1a3I', 'RDEMni3jl65KF37F9JYsJM8DGg', 'pl')).toEqual(chips);
    expect(invokeMock.mock.calls[0][0]).toBe('ytm_next_queue');
    expect(queueArgs(0)).toMatchObject({
      lang: 'pl',
      videoId: '5NV6Rdv1a3I',
      playlistId: 'RDEMni3jl65KF37F9JYsJM8DGg',
      params: 'wAEB',
    });
  });

  it('tunes from the playing song with the chip endpoint and drops that song', async () => {
    invokeMock.mockResolvedValueOnce({
      tracks: [track('5NV6Rdv1a3I'), track('aaaaaaaaaaa')],
      chips: [],
    });
    const tracks = await getRadioTracks('5NV6Rdv1a3I', 'en', false, chips[1]);
    expect(queueArgs(0)).toMatchObject({ playlistId: chips[1].playlistId, params: 'P_Popular' });
    expect(tracks.map((t) => t.id)).toEqual(['aaaaaaaaaaa']);
  });

  it('keeps the plain song radio without a tune and skips local files', async () => {
    invokeMock.mockResolvedValueOnce({ tracks: [], chips: [] });
    await getRadioTracks('5NV6Rdv1a3I', 'en');
    expect(queueArgs(0)).toMatchObject({ playlistId: 'RDAMVM5NV6Rdv1a3I', params: 'wAEB' });
    expect(await getRadioChips('abcdefghijL', 'RDx', 'en')).toEqual([]);
    expect(invokeMock).toHaveBeenCalledTimes(1);
  });
});

describe('radio chip row', () => {
  const render = (el: React.ReactElement) => {
    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    act(() => root.render(el));
    return { host, unmount: () => act(() => root.unmount()) };
  };

  it('marks the selected chip, shows loading and reports the pick', () => {
    const onTune = vi.fn();
    const radio = { chips, active: 1, busy: 2, tuned: true };
    const { host, unmount } = render(<RadioChips radio={radio} label="Tune" onTune={onTune} />);
    const group = host.querySelector('[role="group"]')!;
    expect(group.getAttribute('aria-busy')).toBe('true');
    const pressed = host.querySelectorAll('[aria-pressed="true"]');
    expect(Array.from(pressed).map((b) => b.textContent)).toEqual(['Popular']);
    expect(host.querySelectorAll('button')[2].querySelector('.spin-icon')).not.toBeNull();
    act(() =>
      host.querySelectorAll('button')[3].dispatchEvent(new MouseEvent('click', { bubbles: true }))
    );
    expect(onTune).toHaveBeenCalledWith(3);
    unmount();
  });

  it('is hidden in the queue drawer when the queue is not a radio', () => {
    const base = {
      open: true,
      queue: [],
      queueIndex: 0,
      t: translations.en,
      onClose: () => {},
      onSelectTrack: () => {},
      onTuneRadio: () => {},
    };
    const plain = render(<QueueDrawer {...base} radio={null} />);
    expect(plain.host.querySelector('.radio-chips')).toBeNull();
    plain.unmount();
    const radio = { chips, active: 0, busy: null, tuned: false };
    const tuned = render(<QueueDrawer {...base} radio={radio} />);
    expect(tuned.host.querySelectorAll('.radio-chips .mood-chip')).toHaveLength(chips.length);
    tuned.unmount();
  });
});

describe('tuned radio replaces only what is still to come', () => {
  const tr = (id: string) => ({ id });
  it('keeps played tracks and the current one, drops repeats of them', () => {
    const q = ['a', 'b', 'c', 'd', 'e'].map(tr);
    const next = replaceUpcoming(q, 2, ['c', 'x', 'a', 'y'].map(tr));
    expect(next.map((t) => t.id)).toEqual(['a', 'b', 'c', 'x', 'y']);
  });
});
