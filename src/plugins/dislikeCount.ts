import { fetch } from '@tauri-apps/plugin-http';
import { ZenithPlugin } from './types';
import { isYouTubeVideoId } from '../utils/covers';

const API = 'https://returnyoutubedislikeapi.com/votes?videoId=';

export type Votes = { likes: number; dislikes: number };

const cache = new Map<string, Promise<Votes | null>>();

const count = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v) && v >= 0;

export function parseVotes(data: unknown): Votes | null {
  if (!data || typeof data !== 'object') return null;
  const { likes, dislikes } = data as Record<string, unknown>;
  return count(likes) && count(dislikes) ? { likes, dislikes } : null;
}

/** Liczby z Return YouTube Dislike; null dla pliku z dysku, bez sieci albo gdy serwer nie zna filmu. */
export function fetchVotes(id: string): Promise<Votes | null> {
  if (!isYouTubeVideoId(id)) return Promise.resolve(null);
  const hit = cache.get(id);
  if (hit) return hit;
  if (cache.size > 200) cache.clear();
  const pending = fetch(API + id)
    .then(async (r) => (r.ok ? parseVotes(await r.json()) : null))
    .catch(() => {
      // bez sieci nie zapamiętujemy porażki, żeby powrót do utworu spróbował jeszcze raz
      cache.delete(id);
      return null;
    });
  cache.set(id, pending);
  return pending;
}

export const dislikeCountPlugin: ZenithPlugin = {
  id: 'dislike-count',
  name: 'Thumbs down count',
  category: 'integrations',
  description:
    'Shows under the title in Now playing how many people liked and disliked the song on YouTube, as estimated by Return YouTube Dislike. Its server gets the id of each song you open there.',
  defaultEnabled: false,
};
