import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeAll, describe, expect, it, vi } from 'vitest';

const fetchMock = vi.fn();
vi.mock('@tauri-apps/plugin-http', () => ({ fetch: (...a: unknown[]) => fetchMock(...a) }));

const { parseVotes, fetchVotes } = await import('../plugins/dislikeCount');
const { VoteCounts } = await import('../components/player/VoteCounts');
const { localeOf } = await import('../i18n');

const compact = (lang: 'en' | 'pl', n: number) =>
  new Intl.NumberFormat(localeOf(lang), { notation: 'compact' }).format(n);

const ok = (body: unknown) => Promise.resolve({ ok: true, json: () => Promise.resolve(body) });

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});

describe('dislike count', () => {
  it('takes only non-negative numbers from the answer', () => {
    expect(parseVotes({ likes: 1200, dislikes: 34, rating: 4.9 })).toEqual({
      likes: 1200,
      dislikes: 34,
    });
    expect(parseVotes({ likes: -1, dislikes: 3 })).toBeNull();
    expect(parseVotes({ likes: '5', dislikes: 3 })).toBeNull();
    expect(parseVotes(null)).toBeNull();
  });

  it('asks once per song, never for local files, and tries again after a network error', async () => {
    fetchMock.mockReset();
    expect(await fetchVotes('local:/music/a.flac')).toBeNull();
    expect(fetchMock).not.toHaveBeenCalled();
    fetchMock.mockReturnValueOnce(Promise.reject(new Error('offline')));
    expect(await fetchVotes('aaaaaaaaaaa')).toBeNull();
    fetchMock.mockReturnValueOnce(ok({ likes: 10, dislikes: 2 }));
    expect(await fetchVotes('aaaaaaaaaaa')).toEqual({ likes: 10, dislikes: 2 });
    expect(await fetchVotes('aaaaaaaaaaa')).toEqual({ likes: 10, dislikes: 2 });
    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(fetchMock.mock.calls[0][0]).toBe(
      'https://returnyoutubedislikeapi.com/votes?videoId=aaaaaaaaaaa'
    );
  });

  it('shows compact counts in the chosen language and keeps an empty line while loading', async () => {
    fetchMock.mockReset();
    let answer: (v: unknown) => void = () => undefined;
    fetchMock.mockReturnValueOnce(new Promise((r) => (answer = r)));
    const el = document.createElement('div');
    document.body.appendChild(el);
    const root = createRoot(el);
    await act(async () => root.render(<VoteCounts id="bbbbbbbbbbb" lang="en" />));
    expect(el.querySelector('.player-view-votes')!.textContent).toBe('');
    await act(async () =>
      answer({ ok: true, json: () => Promise.resolve({ likes: 1500, dislikes: 40 }) })
    );
    expect(el.textContent).toBe(`${compact('en', 1500)} likes · 40 dislikes`);
    fetchMock.mockReturnValueOnce(ok({ likes: 2000000, dislikes: 7 }));
    await act(async () => root.render(<VoteCounts id="ccccccccccc" lang="pl" />));
    expect(el.textContent).toBe(`Lubi: ${compact('pl', 2000000)} · Nie lubi: 7`);
    expect(compact('pl', 2000000)).toMatch(/^2\smln$/);
  });
});
