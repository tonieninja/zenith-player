// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async () => 'http://127.0.0.1:4321/cover/tok/'),
}));

import { coverAttrs, initCoverCache } from '../utils/covers';

describe('card covers on HiDPI', () => {
  it('ask the cache for 480 px, which redirects on a miss, and keep 544 px for big covers', async () => {
    (window as unknown as { __TAURI_INTERNALS__: object }).__TAURI_INTERNALS__ = {};
    await initCoverCache();
    const src = 'https://lh3.googleusercontent.com/x=w544-h544';
    const tr = { id: 'x', cover: 'https://lh3.googleusercontent.com/x=w226-h226', coverLarge: src };
    const base = 'http://127.0.0.1:4321/cover/tok/';
    expect(coverAttrs(tr, 'card').src).toBe(`${base}480/${encodeURIComponent(src)}`);
    expect(coverAttrs(tr, 'large').src).toBe(`${base}544/${encodeURIComponent(src)}`);
    const vid = { id: 'abcdefghijk', cover: 'https://i.ytimg.com/vi/abcdefghijk/hqdefault.jpg' };
    expect(coverAttrs(vid, 'card')['data-orig']).toBe(
      'https://i.ytimg.com/vi/abcdefghijk/hq720.jpg'
    );
  });
});
