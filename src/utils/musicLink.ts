/** Wklejony adres rozpoznany w wyszukiwarce; Spotify i kanały po @nazwie rozwiązuje dopiero Rust. */
export type MusicLink =
  | { kind: 'track'; id: string }
  /** `join` to zaproszenie do dopisywania z linku wspólnej listy. */
  | { kind: 'playlist'; id: string; join?: string }
  | { kind: 'album'; id: string }
  | { kind: 'artist'; id: string }
  | { kind: 'handle'; path: string }
  | { kind: 'spotify'; url: string };

const VIDEO = /^[\w-]{11}$/;
const LIST = /^[\w-]{12,}$/;
const CHANNEL = /^UC[\w-]{22}$/;
const SPOTIFY_ID = /^[A-Za-z0-9]{22}$/;

export const linkService = (l: MusicLink) => (l.kind === 'spotify' ? 'Spotify' : 'YouTube Music');

export function parseMusicLink(text: string): MusicLink | null {
  const raw = text.trim();
  if (!raw || /\s/.test(raw)) return null;
  const sp = /^spotify:(track|artist|album|playlist):([A-Za-z0-9]+)$/.exec(raw);
  if (sp) return SPOTIFY_ID.test(sp[2]) ? { kind: 'spotify', url: raw } : null;
  let url: URL;
  try {
    url = new URL(/^https?:\/\//i.test(raw) ? raw : `https://${raw}`);
  } catch {
    return null;
  }
  if (url.protocol !== 'https:' && url.protocol !== 'http:') return null;
  const host = url.hostname.toLowerCase().replace(/^(www|m)\./, '');
  const segs = url.pathname.split('/').filter(Boolean);
  if (host === 'youtu.be') return VIDEO.test(segs[0] ?? '') ? { kind: 'track', id: segs[0] } : null;
  if (host === 'open.spotify.com' || host === 'spotify.link')
    return { kind: 'spotify', url: url.href };
  if (host !== 'youtube.com' && host !== 'music.youtube.com') return null;
  const v = url.searchParams.get('v') ?? '';
  const list = url.searchParams.get('list') ?? '';
  const [first = '', second = ''] = segs;
  if (first === 'watch') return VIDEO.test(v) ? { kind: 'track', id: v } : null;
  if (['shorts', 'embed', 'live'].includes(first)) {
    return VIDEO.test(second) ? { kind: 'track', id: second } : null;
  }
  if (first === 'playlist') {
    if (!LIST.test(list)) return null;
    if (list.startsWith('OLAK5uy_')) return { kind: 'album', id: list };
    const join = url.searchParams.get('jct') ?? '';
    return { kind: 'playlist', id: list, ...(/^[\w-]+$/.test(join) && { join }) };
  }
  if (first === 'channel') return CHANNEL.test(second) ? { kind: 'artist', id: second } : null;
  if (first === 'browse') {
    if (CHANNEL.test(second)) return { kind: 'artist', id: second };
    if (/^MPREb_[\w-]+$/.test(second)) return { kind: 'album', id: second };
    if (/^VL[\w-]{12,}$/.test(second)) return { kind: 'playlist', id: second.slice(2) };
    return null;
  }
  if (first.startsWith('@') && first.length > 1) return { kind: 'handle', path: `/${first}` };
  if ((first === 'c' || first === 'user') && second)
    return { kind: 'handle', path: `/${first}/${second}` };
  return null;
}
