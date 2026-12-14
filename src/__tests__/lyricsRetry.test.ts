// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { LyricsResult } from '../api/youtube';
import { lyricsUnreachable, retryUnreachable } from '../lyrics/fetch';

const none: LyricsResult = { provider: 'Auto', text: null, unreachable: true };
const found: LyricsResult = { provider: 'LRCLib', text: 'la la' };
const missing: LyricsResult = { provider: 'Auto', text: null, failures: [] };

describe('lyrics after the network comes back', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('treats a call error and a result no source answered as worth asking again', () => {
    expect(lyricsUnreachable(null)).toBe(true);
    expect(lyricsUnreachable(none)).toBe(true);
    expect(lyricsUnreachable(missing)).toBe(false);
    expect(lyricsUnreachable(found)).toBe(false);
  });

  it('asks every 15 s until a source answers, then stops', async () => {
    const ask = vi
      .fn<() => Promise<LyricsResult | null>>()
      .mockResolvedValueOnce(none)
      .mockRejectedValueOnce(new Error('offline'))
      .mockResolvedValue(found);
    const got = vi.fn();
    retryUnreachable(ask, got);
    await vi.advanceTimersByTimeAsync(14_999);
    expect(ask).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(15_002);
    expect(ask).toHaveBeenCalledTimes(2);
    expect(got).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(15_000);
    expect(got).toHaveBeenCalledWith(found);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(ask).toHaveBeenCalledTimes(3);
  });

  it('asks at once when the system reports the network is back', async () => {
    const ask = vi.fn<() => Promise<LyricsResult | null>>().mockResolvedValue(found);
    const got = vi.fn();
    retryUnreachable(ask, got);
    window.dispatchEvent(new Event('online'));
    await vi.advanceTimersByTimeAsync(0);
    expect(got).toHaveBeenCalledWith(found);
  });

  it('a definite "no lyrics" ends the retries without replacing anything twice', async () => {
    const ask = vi.fn<() => Promise<LyricsResult | null>>().mockResolvedValue(missing);
    const got = vi.fn();
    retryUnreachable(ask, got);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(ask).toHaveBeenCalledTimes(1);
    expect(got).toHaveBeenCalledWith(missing);
  });

  it('stops when the track changes and gives up after ten minutes', async () => {
    const ask = vi.fn<() => Promise<LyricsResult | null>>().mockResolvedValue(none);
    const stop = retryUnreachable(ask, vi.fn());
    await vi.advanceTimersByTimeAsync(15_000);
    stop();
    window.dispatchEvent(new Event('online'));
    await vi.advanceTimersByTimeAsync(60_000);
    expect(ask).toHaveBeenCalledTimes(1);
    const ask2 = vi.fn<() => Promise<LyricsResult | null>>().mockResolvedValue(none);
    retryUnreachable(ask2, vi.fn());
    await vi.advanceTimersByTimeAsync(20 * 60_000);
    expect(ask2).toHaveBeenCalledTimes(40);
  });
});
