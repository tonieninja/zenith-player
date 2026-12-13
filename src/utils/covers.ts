import { invoke } from '@tauri-apps/api/core';

const LETTER_COVER = 'data:image/svg+xml;charset=utf-8,';

// okładka z liter rysowana lokalnie, żeby nazwy playlist nie szły do zewnętrznego serwisu
export function letterCover(text: string, bg = '#1a1a2e', fg = '#ffffff'): string {
  const t = ([...(text || '?').trim()].slice(0, 2).join('') || '?')
    .toUpperCase()
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect width="100" height="100" fill="${bg}"/><text x="50" y="50" dy=".35em" text-anchor="middle" font-family="Segoe UI,Arial,sans-serif" font-size="40" font-weight="700" fill="${fg}">${t}</text></svg>`;
  return LETTER_COVER + encodeURIComponent(svg);
}

export function isPlaceholderCover(url: string | undefined | null): boolean {
  return !!url && (url.startsWith(LETTER_COVER) || url.includes('ui-avatars'));
}

// stare adresy ui-avatars zapisane w playlistach i historii zamieniamy na lokalne
export function localCover(url: string): string {
  if (!url.includes('ui-avatars.com')) return url;
  const p = new URLSearchParams(url.split('?')[1] || '');
  const hex = (v: string | null, d: string) => '#' + (/^[0-9a-f]{3,8}$/i.test(v || '') ? v : d);
  return letterCover(
    p.get('name') || '?',
    hex(p.get('background'), '1a1a2e'),
    hex(p.get('color'), 'fff')
  );
}

// nuta zamiast „?”, który wyglądał jak zepsuty obrazek; prefiks LETTER_COVER, by isPlaceholderCover ją rozpoznał
const FALLBACK_AVATAR =
  LETTER_COVER +
  encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect width="100" height="100" fill="#161821"/><g transform="translate(32 32) scale(1.5)" fill="none" stroke="#6b7280" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></g></svg>'
  );

const YTIMG = 'https://i.ytimg.com/vi/';

/** Plik z dysku: Rust daje mu 11 znaków z „L” na końcu, którego id z YouTube nigdy nie mają. */
export function isLocalTrackId(id: string | undefined | null): boolean {
  return !!id && /^[\w-]{10}L$/.test(id);
}

export function isYouTubeVideoId(id: string | undefined | null): boolean {
  return !!id && /^[\w-]{11}$/.test(id) && !isLocalTrackId(id);
}

const COVER_HOSTS =
  /^https:\/\/(i9?\.ytimg\.com|lh3\.googleusercontent\.com|yt3\.ggpht\.com|yt3\.googleusercontent\.com)\//;
let coverBase = '';

export async function initCoverCache(): Promise<void> {
  if (typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window)) return;
  const base = await invoke<string>('cover_cache_base').catch(() => '');
  if (/^http:\/\/127\.0\.0\.1:\d+\/cover\/[^/]+\/$/.test(base)) coverBase = base;
}

export function cachedCoverUrl(src: string, px: 120 | 240 | 480 | 544): string {
  if (!coverBase || !src || !COVER_HOSTS.test(src)) return src;
  return `${coverBase}${px}/${encodeURIComponent(src)}`;
}

/** Gotowe rozmycie tej samej okładki; pusty, gdy okładka nie idzie przez nasz serwer. */
export function backdropUrl(src: string): string {
  return coverBase && src.startsWith(coverBase) ? src.replace(/\/\d+\/([^/]+)$/, '/40/$1') : '';
}

// okładkę z tagów czyta Rust; plik bez niej odda 404, a obrazek zamieni się wtedy w nutę
const fileCover = (id: string, px: 120 | 240 | 480 | 544) =>
  coverBase && isLocalTrackId(id) ? `${coverBase}${px}/local%3A${id}` : '';

/** Adres dużej (albo małej) okładki utworu do użycia poza listami: w motywie, mini oknie i wtyczkach. */
export function trackCover(track: CoverTrack, small = false): string {
  const own = small ? track.coverSmall || track.cover : track.coverLarge || track.cover;
  return own || fileCover(track.id, small ? 120 : 544);
}

type CoverTrack = {
  id: string;
  cover?: string;
  coverSmall?: string;
  coverLarge?: string;
};

export function coverAttrs(
  track: CoverTrack,
  size: 'thumb' | 'small' | 'medium' | 'card' | 'large' = 'small'
) {
  const big = size === 'large' || size === 'card';
  let src = localCover(
    big
      ? track.coverLarge || track.cover || track.coverSmall || ''
      : size === 'medium'
        ? track.cover || track.coverLarge || track.coverSmall || ''
        : track.coverSmall || track.cover || track.coverLarge || ''
  );
  // 544 serwer zwraca dopiero po pobraniu i przeskalowaniu, więc zostaje dla okładek stojących samotnie
  const px = size === 'large' ? 544 : size === 'card' ? 480 : size === 'thumb' ? 120 : 240;
  // React pomija pusty src, a obrazek bez niego nie da load ani error, więc mieniłby się bez końca
  if (!src)
    src = isYouTubeVideoId(track.id)
      ? `${YTIMG}${track.id}/${big ? 'hq720' : 'mqdefault'}.jpg`
      : fileCover(track.id, px) || FALLBACK_AVATAR;
  // hqdefault ma czarne pasy widoczne w kwadratowym kadrze, a hq720 i mqdefault to czyste 16:9
  if (big && src.startsWith(YTIMG)) src = src.replace(/\/hqdefault\.jpg$/, '/hq720.jpg');
  const cached = cachedCoverUrl(src, px);
  return {
    src: cached,
    onLoad: imgLoaded,
    onError: imgErr,
    ...(cached !== src ? { 'data-orig': src } : {}),
    ...(isYouTubeVideoId(track.id) ? { 'data-video-id': track.id } : {}),
  };
}

// YouTube na brakujący rozmiar oddaje 404 z szarą zaślepką 120×90, którą przeglądarka bierze za udany obrazek
const YT_STUB = /ytimg\.com\/vi\/[\w-]+\/(maxresdefault|hq720|sddefault|hqdefault|mqdefault)\./;

const decoded = (u: string) => {
  try {
    return decodeURIComponent(u);
  } catch {
    return u;
  }
};

// do pierwszego load ramka okładki mieni się w CSS, więc nuta z imgErr znaczy tylko brak albo błąd obrazka
export function imgLoaded(e: React.SyntheticEvent<HTMLImageElement>) {
  const el = e.currentTarget;
  if (
    el.naturalWidth === 120 &&
    el.naturalHeight === 90 &&
    YT_STUB.test(decoded(el.currentSrc || el.src))
  ) {
    imgErr(e, true);
    return;
  }
  el.dataset.loaded = '1';
}

const YT_BIG = /\/(maxresdefault|hq720|sddefault)\.jpg/;

/** Następny adres okładki po błędzie albo zaślepce; null, gdy została już tylko nuta. */
export function nextCover(src: string, videoId = '', stub = false): string | null {
  // hqdefault ma każdy film z miniaturami, a większe rozmiary YouTube robi tylko dla części
  if (YT_BIG.test(src)) return src.replace(YT_BIG, '/hqdefault.jpg');
  const size = src.match(/=w(\d+)-h\d+/i);
  if (size) {
    const w = Number(size[1]);
    if (w > 544) return src.replace(/=w\d+-h\d+/i, '=w544-h544');
    if (w > 226) return src.replace(/=w\d+-h\d+/i, '=w226-h226');
  }
  const sSize = src.match(/=s(\d+)/i);
  if (sSize && Number(sSize[1]) > 226) return src.replace(/=s\d+/i, '=s226');
  // zaślepka na hqdefault znaczy film bez miniatur, a default.jpg oddałby ją jako zwykły obrazek 120×90
  if (!stub && src.includes('hqdefault')) return src.replace('hqdefault', 'mqdefault');
  if (!stub && src.includes('mqdefault')) return src.replace('mqdefault', 'default');
  if (videoId && !src.includes(`/vi/${videoId}/`)) return `${YTIMG}${videoId}/hqdefault.jpg`;
  return null;
}

export function imgErr(e: React.SyntheticEvent<HTMLImageElement>, stub = false) {
  const el = e.currentTarget;
  const src = el.getAttribute('src') || el.src || '';
  // React daje temu samemu <img> okładkę kolejnego utworu, a stan łańcucha poprzedniej blokowałby zapas
  if (el.dataset.coverSet !== undefined && el.dataset.coverSet !== src) {
    delete el.dataset.coverFail;
    delete el.dataset.origTried;
  }
  if (el.dataset.coverFail === '1') return;
  const go = (url: string) => {
    el.dataset.coverSet = url;
    el.src = url;
  };

  let base = src;
  const orig = el.dataset.orig;
  if (orig && src !== orig && el.dataset.origTried !== orig) {
    el.dataset.origTried = orig;
    // pamięć okładek przekierowała do CDN, więc ten sam adres wprost dałby znowu zaślepkę
    if (!stub) {
      go(orig);
      return;
    }
    base = orig;
  }

  const next = nextCover(base, el.dataset.videoId, stub);
  if (next) {
    go(next);
    return;
  }
  el.dataset.coverFail = '1';
  el.dataset.coverSet = src;
  if (!isPlaceholderCover(src)) go(FALLBACK_AVATAR);
}
