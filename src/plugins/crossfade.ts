import { ZenithPlugin } from './types';

export const crossfadePlugin: ZenithPlugin = {
  id: 'crossfade',
  name: 'Crossfade',
  category: 'playback',
  description:
    'Equal-power blends between tracks near the end and on manual skips. Albums can play gapless instead.',
  defaultEnabled: false,
  core: 'toggle',
};

export const CROSSFADE_SECS_KEY = 'zenith_crossfade_secs';
export const CROSSFADE_DEFAULT_SECS = 6;
export const CROSSFADE_MIN_SECS = 2;
export const CROSSFADE_MAX_SECS = 12;

export function getCrossfadeSeconds(): number {
  const raw = Number(localStorage.getItem(CROSSFADE_SECS_KEY));
  if (Number.isFinite(raw) && raw >= CROSSFADE_MIN_SECS && raw <= CROSSFADE_MAX_SECS) return raw;
  return CROSSFADE_DEFAULT_SECS;
}

export function saveCrossfadeSeconds(secs: number) {
  localStorage.setItem(CROSSFADE_SECS_KEY, String(secs));
}

export const AUTOMIX_KEY = 'zenith_automix';

export function getAutomix(): boolean {
  return localStorage.getItem(AUTOMIX_KEY) === '1';
}

export function saveAutomix(on: boolean) {
  localStorage.setItem(AUTOMIX_KEY, on ? '1' : '0');
}

// przejścia prowadzi Rust, więc zmiana ustawienia musi od razu trafić do jego planu
export const PLAN_CHANGED_EVENT = 'zenith-plan-changed';

export const GAPLESS_ALBUMS_KEY = 'zenith_gapless_albums';
export const GAPLESS_LEAD_SECS = 0.6;
export const GAPLESS_BLEND_SECS = 0.08;
export const GAPLESS_PREROLL_SECS = 12;

export function getGaplessAlbums(): boolean {
  return localStorage.getItem(GAPLESS_ALBUMS_KEY) !== '0';
}

export function saveGaplessAlbums(on: boolean) {
  localStorage.setItem(GAPLESS_ALBUMS_KEY, on ? '1' : '0');
}

// to samo sprawdzenie robi Rust (headless::other_album); bez danych o albumie zostaje gapless
export function otherAlbum(
  a?: { album?: string; albumId?: string },
  b?: { album?: string; albumId?: string }
): boolean {
  if (a?.albumId && b?.albumId) return a.albumId !== b.albumId;
  return !!a?.album && !!b?.album && a.album !== b.album;
}

export type AutoTransition = { at: number; fade: number } | null;

export function planAutoTransition(opts: {
  crossfadeOn: boolean;
  crossfadeSecs: number;
  gapless: boolean;
  remaining: number;
}): AutoTransition {
  const { crossfadeOn, crossfadeSecs, gapless, remaining } = opts;
  if (!(remaining > 0)) return null;
  if (gapless) {
    if (remaining <= GAPLESS_LEAD_SECS && remaining > 0.03)
      return { at: remaining, fade: GAPLESS_BLEND_SECS };
    return null;
  }
  if (crossfadeOn && remaining <= crossfadeSecs && remaining > 0.35)
    return { at: remaining, fade: Math.max(1, remaining) };
  return null;
}

export function isAlbumCollectionId(id: string | null | undefined): boolean {
  if (!id) return false;
  const plain = id.startsWith('VL') ? id.slice(2) : id;
  return plain.startsWith('MPREb') || plain.startsWith('OLAK5uy');
}
