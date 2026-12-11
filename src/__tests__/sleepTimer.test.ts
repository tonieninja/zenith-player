import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  getSleep,
  registerSleepTimerCallback,
  setSleep,
  sleepHolds,
  sleepInMinutes,
  sleepSecondsLeft,
  sleepStopsHere,
  sleepTimerPlugin,
  subscribeSleep,
} from '../plugins/sleepTimer';

describe('sleep timer', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    setSleep(null);
    vi.useRealTimers();
  });

  it('fires once and never arms itself again', () => {
    const cb = vi.fn();
    registerSleepTimerCallback(cb);
    sleepInMinutes(15);
    expect(sleepSecondsLeft()).toBe(900);
    vi.advanceTimersByTime(15 * 60_000 - 1);
    expect(cb).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(cb).toHaveBeenCalledTimes(1);
    expect(getSleep()).toBeNull();
    sleepTimerPlugin.onPlayStateChange?.(true);
    sleepTimerPlugin.onNowPlaying?.({ isPlaying: true } as never);
    vi.advanceTimersByTime(120 * 60_000);
    expect(cb).toHaveBeenCalledTimes(1);
  });

  it('a new choice replaces the old one, and turning the plugin off cancels it', () => {
    const cb = vi.fn();
    registerSleepTimerCallback(cb);
    sleepInMinutes(15);
    vi.advanceTimersByTime(10 * 60_000);
    sleepInMinutes(45);
    vi.advanceTimersByTime(40 * 60_000);
    expect(cb).not.toHaveBeenCalled();
    sleepTimerPlugin.onDisable?.();
    vi.advanceTimersByTime(60 * 60_000);
    expect(cb).not.toHaveBeenCalled();
    expect(getSleep()).toBeNull();
  });

  it('after this track stops at the next end; end of queue only at the last one', () => {
    setSleep({ kind: 'track' });
    expect(sleepHolds(false)).toBe(true);
    expect(sleepStopsHere(false)).toBe(true);
    expect(sleepStopsHere(false)).toBe(false);

    setSleep({ kind: 'queue' });
    expect(sleepStopsHere(false)).toBe(false);
    expect(sleepHolds(true)).toBe(true);
    expect(sleepStopsHere(true)).toBe(true);
    expect(getSleep()).toBeNull();
  });

  it('a deadline already in the past (window rebuilt late) is dropped, and listeners hear every change', () => {
    const heard = vi.fn();
    const off = subscribeSleep(heard);
    setSleep({ kind: 'time', endsAt: Date.now() - 1 });
    expect(getSleep()).toBeNull();
    setSleep({ kind: 'queue' });
    off();
    setSleep(null);
    expect(heard).toHaveBeenCalledTimes(2);
  });
});
