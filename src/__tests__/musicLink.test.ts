import { describe, expect, it } from 'vitest';
import { parseMusicLink } from '../utils/musicLink';

const sp = '4cOdK2wGLETKBW3PvgPWqT';

describe('pasted music links', () => {
  it.each([
    ['https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PLx', { kind: 'track', id: 'dQw4w9WgXcQ' }],
    ['music.youtube.com/watch?v=dQw4w9WgXcQ', { kind: 'track', id: 'dQw4w9WgXcQ' }],
    ['https://youtu.be/dQw4w9WgXcQ?si=abc', { kind: 'track', id: 'dQw4w9WgXcQ' }],
    ['https://m.youtube.com/shorts/dQw4w9WgXcQ', { kind: 'track', id: 'dQw4w9WgXcQ' }],
    [
      'https://music.youtube.com/playlist?list=PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI',
      { kind: 'playlist', id: 'PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI' },
    ],
    [
      'https://music.youtube.com/playlist?list=PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI&jct=kM9w_qL-3s&si=x',
      { kind: 'playlist', id: 'PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI', join: 'kM9w_qL-3s' },
    ],
    [
      'https://music.youtube.com/playlist?list=OLAK5uy_kq4X9aP3ZV0m2FL9q2xPGZ3uX1hDkqk9Y',
      { kind: 'album', id: 'OLAK5uy_kq4X9aP3ZV0m2FL9q2xPGZ3uX1hDkqk9Y' },
    ],
    [
      'https://music.youtube.com/browse/MPREb_bqWA6mAZFWS',
      { kind: 'album', id: 'MPREb_bqWA6mAZFWS' },
    ],
    [
      'https://music.youtube.com/browse/VLPLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI',
      { kind: 'playlist', id: 'PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI' },
    ],
    [
      'https://www.youtube.com/channel/UC_kRDKYrUlrbtrSiyu5Tflg',
      { kind: 'artist', id: 'UC_kRDKYrUlrbtrSiyu5Tflg' },
    ],
    ['https://www.youtube.com/@daftpunk', { kind: 'handle', path: '/@daftpunk' }],
    ['https://www.youtube.com/@daftpunk/videos', { kind: 'handle', path: '/@daftpunk' }],
    ['https://www.youtube.com/c/DaftPunk', { kind: 'handle', path: '/c/DaftPunk' }],
    [
      `https://open.spotify.com/intl-pl/track/${sp}?si=1`,
      { kind: 'spotify', url: `https://open.spotify.com/intl-pl/track/${sp}?si=1` },
    ],
    [`spotify:album:${sp}`, { kind: 'spotify', url: `spotify:album:${sp}` }],
  ])('%s', (text, link) => {
    expect(parseMusicLink(text)).toEqual(link);
  });

  it.each([
    'daft punk get lucky',
    'https://www.youtube.com/watch?v=short',
    'https://www.youtube.com/@',
    'https://youtube.com.evil.com/watch?v=dQw4w9WgXcQ',
    'https://example.com/watch?v=dQw4w9WgXcQ',
    'ftp://youtube.com/watch?v=dQw4w9WgXcQ',
    'spotify:track:short',
    'https://www.youtube.com/feed/trending',
  ])('%s is searched as text', (text) => {
    expect(parseMusicLink(text)).toBeNull();
  });
});
