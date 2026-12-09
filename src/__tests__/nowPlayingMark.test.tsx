import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it, vi } from 'vitest';
import { RowPlayIcon } from '../components/ui/NowPlayingMark';
import { setNowPlaying } from '../utils/nowPlaying';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('now playing mark', () => {
  it('shows bars only on the playing row, and a click there pauses instead of restarting', () => {
    const host = document.createElement('div');
    const root = createRoot(host);
    const row = vi.fn();
    const toggle = vi.fn();
    act(() =>
      root.render(
        <button type="button" onClick={row}>
          <RowPlayIcon id="aaaaaaaaaaa" />
          <RowPlayIcon id="bbbbbbbbbbb" />
        </button>
      )
    );
    const [a, b] = host.querySelectorAll('.search-result-play-icon');
    expect(host.querySelector('.np-bars')).toBeNull();

    act(() => setNowPlaying('aaaaaaaaaaa', true, toggle));
    expect(a.classList.contains('is-current')).toBe(true);
    expect(a.querySelector('.np-bars')?.hasAttribute('data-paused')).toBe(false);
    expect(b.querySelector('.np-bars')).toBeNull();

    act(() => (a as HTMLElement).click());
    expect(toggle).toHaveBeenCalledTimes(1);
    expect(row).not.toHaveBeenCalled();
    act(() => (b as HTMLElement).click());
    expect(row).toHaveBeenCalledTimes(1);

    act(() => setNowPlaying('aaaaaaaaaaa', false, toggle));
    expect(a.querySelector('.np-bars')?.hasAttribute('data-paused')).toBe(true);
    act(() => setNowPlaying(null, false, toggle));
    act(() => root.unmount());
  });
});
