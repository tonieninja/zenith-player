import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createRoomFollower, type RoomState } from '../plugins/listeningRoom';

const state = (trackId: string, position: number, isPlaying = true): RoomState => ({
  trackId,
  title: '',
  artist: '',
  position,
  isPlaying,
  hostId: 'h',
  sentAt: Date.now(),
});

// odtwarzacz gościa: otwarcie utworu kończy się dopiero po loaded()
function guest(trackId: string | null = null) {
  const g = {
    id: trackId,
    t: 0,
    paused: true,
    opened: [] as [string, number, boolean][],
    seeks: [] as number[],
    loaded: () => {},
  };
  const follow = createRoomFollower({
    trackId: () => g.id,
    open: (s, at) => {
      g.opened.push([s.trackId, at, s.isPlaying]);
      g.id = s.trackId;
      return new Promise<void>((r) => {
        g.loaded = () => {
          g.t = at;
          g.paused = !s.isPlaying;
          r();
        };
      });
    },
    time: () => g.t,
    seek: (t) => void g.seeks.push((g.t = t)),
    paused: () => g.paused,
    setPlaying: (on) => void (g.paused = !on),
  });
  return { g, follow };
}
const settle = () => vi.advanceTimersByTimeAsync(0);

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

it('a guest who joins mid-song starts at the host position without a jump', async () => {
  const { g, follow } = guest();
  follow({ ...state('a', 60), sentAt: Date.now() - 2000 });
  expect(g.opened).toEqual([['a', 62, true]]);
  expect(g.seeks).toEqual([]);
  vi.advanceTimersByTime(800);
  g.loaded();
  await settle();
  expect(g.seeks).toEqual([]);
});

it('a slow load catches up once, right after it ends', async () => {
  const { g, follow } = guest();
  follow(state('a', 60));
  vi.advanceTimersByTime(5000);
  follow(state('a', 65));
  expect([g.opened.length, g.seeks.length]).toEqual([1, 0]);
  g.loaded();
  await settle();
  expect(g.seeks).toEqual([65]);
});

it('the host pausing while the guest loads leaves the guest paused', async () => {
  const { g, follow } = guest();
  follow(state('a', 60));
  follow(state('a', 60, false));
  g.loaded();
  await settle();
  expect(g.paused).toBe(true);
});

it('a song change during a load follows the newest song', async () => {
  const { g, follow } = guest();
  follow(state('a', 60));
  const first = g.loaded;
  follow(state('b', 0));
  first();
  await settle();
  // „b” wciąż się ładuje, choć „a” już skończyło
  follow(state('b', 4));
  expect(g.opened.map(([id]) => id)).toEqual(['a', 'b']);
  expect(g.seeks).toEqual([]);
});

it('keeps small drift, fixes a big one and mirrors pause', async () => {
  const { g, follow } = guest('a');
  Object.assign(g, { t: 59.5, paused: false });
  follow(state('a', 60));
  expect(g.seeks).toEqual([]);
  follow(state('a', 80, false));
  expect([g.seeks, g.paused, g.opened]).toEqual([[80], true, []]);
});
