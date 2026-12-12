import { storedFlag } from '../lyrics/flag';
import { ZenithPlugin } from './types';

export const crossfadePlugin: ZenithPlugin = {
  id: 'crossfade',
  name: 'Crossfade',
  description:
    'Equal-power blends between tracks near the end and on manual skips. Albums can play gapless instead.',
  defaultEnabled: false,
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

// przejścia prowadzi Rust, więc zmiana ustawienia musi od razu trafić do jego planu
export const PLAN_CHANGED_EVENT = 'zenith-plan-changed';

export function saveCrossfadeSeconds(secs: number) {
  localStorage.setItem(CROSSFADE_SECS_KEY, String(secs));
  window.dispatchEvent(new Event(PLAN_CHANGED_EVENT));
}

export const automix = storedFlag('zenith_automix');
export const gaplessAlbums = storedFlag('zenith_gapless_albums', () => true);
export const GAPLESS_LEAD_SECS = 0.6;
export const GAPLESS_BLEND_SECS = 0.08;
export const GAPLESS_PREROLL_SECS = 12;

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
