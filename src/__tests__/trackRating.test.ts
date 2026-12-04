import { describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: unknown) => invoke(cmd, args),
}));
vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(async () => {}),
  emitTo: vi.fn(async () => {}),
  listen: vi.fn(async () => () => {}),
}));

import {
  getTrackLikeStatus,
  likeEndpointFor,
  nextLikeStatus,
  SessionExpiredError,
  setTrackRating,
} from '../api/youtube';

describe('YouTube Music like / dislike', () => {
  it('uses like, dislike and removelike endpoints', () => {
    expect(likeEndpointFor('LIKE')).toBe('like/like');
    expect(likeEndpointFor('DISLIKE')).toBe('like/dislike');
    expect(likeEndpointFor('INDIFFERENT')).toBe('like/removelike');
  });

  it('toggles a thumb off when it is clicked again', () => {
    expect(nextLikeStatus('INDIFFERENT', 'like')).toBe('LIKE');
    expect(nextLikeStatus('LIKE', 'like')).toBe('INDIFFERENT');
    expect(nextLikeStatus('LIKE', 'dislike')).toBe('DISLIKE');
    expect(nextLikeStatus('DISLIKE', 'dislike')).toBe('INDIFFERENT');
    expect(nextLikeStatus('DISLIKE', 'like')).toBe('LIKE');
  });
});

describe('like state through the backend', () => {
  it('asks only for YouTube tracks', async () => {
    invoke.mockResolvedValueOnce('LIKE');
    expect(await getTrackLikeStatus('abcdefghijk', 'en')).toBe('LIKE');
    expect(invoke).toHaveBeenCalledWith('ytm_like_status', { lang: 'en', videoId: 'abcdefghijk' });
    expect(await getTrackLikeStatus('abcdefghijL', 'en')).toBeNull();
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it('sends the rating as an action and turns a lost session into SessionExpiredError', async () => {
    invoke.mockReset();
    invoke.mockResolvedValueOnce(null).mockRejectedValueOnce('session expired');
    await setTrackRating('abcdefghijk', 'DISLIKE', 'en');
    expect(invoke).toHaveBeenCalledWith('ytm_action', {
      lang: 'en',
      endpoint: 'like/dislike',
      body: { target: { videoId: 'abcdefghijk' } },
    });
    await expect(setTrackRating('abcdefghijk', 'LIKE', 'en')).rejects.toBeInstanceOf(
      SessionExpiredError
    );
  });
});
