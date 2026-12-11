import { describe, expect, it, vi } from 'vitest';

const invokeMock = vi.fn(async (_cmd: string, _args: { play: { listened: number } }) => undefined);
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args: { play: { listened: number } }) => invokeMock(cmd, args),
}));

import { playLogRepeat, playLogSwitch, playLogTick } from '../utils/playLog';

const song = { id: 'aaaaaaaaaaa', type: 'track' as const, title: 'A', artist: 'B', cover: '' };
const logged = () =>
  invokeMock.mock.calls.map((c) => (c[1] as { play: { listened: number } }).play);

// gra od pozycji `from` przez `secs` sekund, z odczytem co `every` sekund
function play(from: number, secs: number, every = 1) {
  for (let s = every; s <= secs; s += every) {
    vi.advanceTimersByTime(every * 1000);
    playLogTick(song.id, from + s);
  }
}

describe('play log', () => {
  it('counts every repeat of one song and the song playing at quit', () => {
    vi.useFakeTimers();
    invokeMock.mockClear();
    playLogSwitch(song);
    play(0, 180);
    playLogRepeat();
    play(0, 40);
    playLogSwitch(null);
    expect(logged().map((p) => p.listened)).toEqual([180, 40]);
    playLogRepeat();
    expect(invokeMock).toHaveBeenCalledTimes(2);
    vi.useRealTimers();
  });

  it('counts heard seconds, not a seek to the end, and keeps rare reads from a hidden window', () => {
    vi.useFakeTimers();
    invokeMock.mockClear();
    playLogSwitch(song);
    play(0, 20);
    vi.advanceTimersByTime(500);
    playLogTick(song.id, 230);
    play(230, 10);
    playLogTick(song.id, 5);
    play(5, 120, 60);
    playLogSwitch(null);
    // 20 + 10 + 120 zagranych i 2 s tolerancji na odczyt tuż przed przewinięciem
    expect(logged()[0].listened).toBe(152);
    vi.useRealTimers();
  });

  it('a seek made while paused is not listening', () => {
    vi.useFakeTimers();
    invokeMock.mockClear();
    playLogSwitch(song);
    play(0, 10);
    vi.advanceTimersByTime(60_000);
    playLogTick(song.id, 200, false);
    play(200, 5);
    playLogSwitch(null);
    expect(logged()[0].listened).toBe(15);
    vi.useRealTimers();
  });
});
