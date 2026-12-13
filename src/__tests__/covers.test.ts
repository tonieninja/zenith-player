// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import type React from 'react';
import {
  coverAttrs,
  imgErr,
  imgLoaded,
  isPlaceholderCover,
  letterCover,
  localCover,
  nextCover,
} from '../utils/covers';

const svgOf = (u: string) => decodeURIComponent(u.split(',')[1]);

describe('letterCover', () => {
  it('draws two uppercase letters locally and escapes markup', () => {
    const u = letterCover('chill vibes');
    expect(u.startsWith('data:image/svg+xml')).toBe(true);
    expect(svgOf(u)).toContain('>CH</text>');
    expect(svgOf(letterCover('<a'))).toContain('>&lt;A</text>');
    expect(svgOf(letterCover(''))).toContain('>?</text>');
  });

  it('turns stored ui-avatars links into local covers', () => {
    const old =
      'https://ui-avatars.com/api/?name=Ro&background=1a1a2e&color=fff&size=540&bold=true';
    const u = localCover(old);
    expect(u).not.toContain('ui-avatars');
    expect(svgOf(u)).toContain('>RO</text>');
    expect(svgOf(u)).toContain('fill="#1a1a2e"');
    expect(
      svgOf(localCover('https://ui-avatars.com/api/?name=x&background="/><script>'))
    ).not.toContain('<script>');
    expect(localCover('https://i.ytimg.com/vi/abc/hqdefault.jpg')).toBe(
      'https://i.ytimg.com/vi/abc/hqdefault.jpg'
    );
  });

  it('recognises old and new placeholders', () => {
    expect(isPlaceholderCover(letterCover('a'))).toBe(true);
    expect(isPlaceholderCover('https://ui-avatars.com/api/?name=a')).toBe(true);
    expect(isPlaceholderCover('https://i.ytimg.com/vi/abc/hqdefault.jpg')).toBe(false);
    expect(isPlaceholderCover(undefined)).toBe(false);
  });
});

describe('coverAttrs', () => {
  const tr = {
    id: 'x',
    cover: 'c=w226-h226',
    coverSmall: 's=w120-h120',
    coverLarge: 'l=w544-h544',
  };

  it('gives cards the medium cover so they stay sharp without the 544 px file', () => {
    expect(coverAttrs(tr, 'medium').src).toBe('c=w226-h226');
    expect(coverAttrs(tr, 'small').src).toBe('s=w120-h120');
    expect(coverAttrs(tr, 'large').src).toBe('l=w544-h544');
    expect(coverAttrs({ id: 'x', coverLarge: 'l' }, 'medium').src).toBe('l');
  });

  it('swaps the letterboxed hqdefault for hq720 in large covers and falls back when it is missing', () => {
    const vid = { id: 'abcdefghijk', cover: 'https://i.ytimg.com/vi/abcdefghijk/hqdefault.jpg' };
    expect(coverAttrs(vid, 'large').src).toBe('https://i.ytimg.com/vi/abcdefghijk/hq720.jpg');
    expect(coverAttrs(vid, 'medium').src).toBe('https://i.ytimg.com/vi/abcdefghijk/hqdefault.jpg');
    const img = document.createElement('img');
    img.src = 'https://i.ytimg.com/vi/abcdefghijk/hq720.jpg';
    imgErr({ currentTarget: img } as unknown as React.SyntheticEvent<HTMLImageElement>);
    expect(img.src).toBe('https://i.ytimg.com/vi/abcdefghijk/hqdefault.jpg');
  });

  it('treats the gray 120x90 YouTube stub as a missing image, but not default.jpg', () => {
    const load = (src: string) => {
      const img = document.createElement('img');
      img.src = src;
      Object.defineProperty(img, 'naturalWidth', { value: 120 });
      Object.defineProperty(img, 'naturalHeight', { value: 90 });
      imgLoaded({ currentTarget: img } as unknown as React.SyntheticEvent<HTMLImageElement>);
      return img;
    };
    const stub = load('https://i.ytimg.com/vi/K4DyBUG242c/hq720.jpg');
    expect(stub.src).toBe('https://i.ytimg.com/vi/K4DyBUG242c/hqdefault.jpg');
    expect(stub.dataset.loaded).toBeUndefined();
    const real = load('https://i.ytimg.com/vi/K4DyBUG242c/default.jpg');
    expect(real.src).toBe('https://i.ytimg.com/vi/K4DyBUG242c/default.jpg');
    expect(real.dataset.loaded).toBe('1');
  });

  it('never leaves src empty, so the loading shimmer always ends', () => {
    expect(coverAttrs({ id: 'abcdefghijk' }, 'thumb').src).toBe(
      'https://i.ytimg.com/vi/abcdefghijk/hqdefault.jpg'
    );
    expect(isPlaceholderCover(coverAttrs({ id: 'MPREb_x1y2z3' }).src)).toBe(true);
  });

  it('ends on a placeholder it recognises, so a failing fallback cannot loop', () => {
    const img = document.createElement('img');
    img.src = 'https://lh3.googleusercontent.com/x=s100';
    const err = () =>
      imgErr({ currentTarget: img } as unknown as React.SyntheticEvent<HTMLImageElement>);
    err();
    expect(isPlaceholderCover(img.src)).toBe(true);
    expect(decodeURIComponent(img.src)).not.toContain('>?<');
    const placeholder = img.src;
    err();
    expect(img.src).toBe(placeholder);
  });

  it('does not settle on default.jpg once hqdefault turned out to be the stub', () => {
    const img = document.createElement('img');
    img.src = 'https://i.ytimg.com/vi/abcdefghijk/hqdefault.jpg';
    img.dataset.videoId = 'abcdefghijk';
    Object.defineProperty(img, 'naturalWidth', { value: 120 });
    Object.defineProperty(img, 'naturalHeight', { value: 90 });
    imgLoaded({ currentTarget: img } as unknown as React.SyntheticEvent<HTMLImageElement>);
    expect(isPlaceholderCover(img.src)).toBe(true);
  });

  it('skips the pointless direct retry when the cached cover redirected to the stub', () => {
    const img = document.createElement('img');
    const orig = 'https://i.ytimg.com/vi/K4DyBUG242c/sddefault.jpg';
    img.src = `http://127.0.0.1:9/cover/t/240/${encodeURIComponent(orig)}`;
    img.dataset.orig = orig;
    Object.defineProperty(img, 'naturalWidth', { value: 120 });
    Object.defineProperty(img, 'naturalHeight', { value: 90 });
    imgLoaded({ currentTarget: img } as unknown as React.SyntheticEvent<HTMLImageElement>);
    expect(img.src).toBe('https://i.ytimg.com/vi/K4DyBUG242c/hqdefault.jpg');
  });

  it('falls back again when the same element gets the next track after a failure', () => {
    const img = document.createElement('img');
    const err = () =>
      imgErr({ currentTarget: img } as unknown as React.SyntheticEvent<HTMLImageElement>);
    img.setAttribute('src', 'https://lh3.googleusercontent.com/x=s100');
    err();
    expect(isPlaceholderCover(img.src)).toBe(true);
    img.setAttribute('src', 'https://i.ytimg.com/vi/K4DyBUG242c/hq720.jpg');
    err();
    expect(img.src).toBe('https://i.ytimg.com/vi/K4DyBUG242c/hqdefault.jpg');
  });
});

describe('nextCover', () => {
  const chain = (src: string, videoId = '', stub = false) => {
    const out: string[] = [];
    for (let u: string | null = src; u && out.length < 10; u = nextCover(u, videoId, stub)) {
      out.push(u);
    }
    return out;
  };
  const yt = (f: string, id = 'K4DyBUG242c') => `https://i.ytimg.com/vi/${id}/${f}.jpg`;

  it('walks big YouTube sizes down to the ones every video has', () => {
    expect(chain(yt('hq720'))).toEqual([
      yt('hq720'),
      yt('hqdefault'),
      yt('mqdefault'),
      yt('default'),
    ]);
    expect(nextCover(yt('sddefault'))).toBe(yt('hqdefault'));
    expect(nextCover(yt('maxresdefault'))).toBe(yt('hqdefault'));
  });

  it('after a stub on a base size goes to the video frame, never to default.jpg', () => {
    expect(nextCover(yt('hqdefault'), 'K4DyBUG242c', true)).toBeNull();
    expect(nextCover(yt('mqdefault'), 'K4DyBUG242c', true)).toBeNull();
    expect(nextCover(yt('hqdefault', 'otherVideo1'), 'K4DyBUG242c', true)).toBe(yt('hqdefault'));
    // brak hq720 to nie brak całego filmu
    expect(nextCover(yt('hq720'), '', true)).toBe(yt('hqdefault'));
  });

  it('shrinks Google covers before trying the video frame', () => {
    expect(chain('https://lh3.googleusercontent.com/a=w1200-h1200-l90-rj', 'K4DyBUG242c')).toEqual([
      'https://lh3.googleusercontent.com/a=w1200-h1200-l90-rj',
      'https://lh3.googleusercontent.com/a=w544-h544-l90-rj',
      'https://lh3.googleusercontent.com/a=w226-h226-l90-rj',
      yt('hqdefault'),
      yt('mqdefault'),
      yt('default'),
    ]);
    expect(nextCover('https://yt3.ggpht.com/a=s900')).toBe('https://yt3.ggpht.com/a=s226');
    expect(nextCover('https://yt3.ggpht.com/a=s100')).toBeNull();
  });
});
