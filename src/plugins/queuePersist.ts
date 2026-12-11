import { Track } from '../api/youtube';
import { tidyByline } from '../utils/feed';
import { knownDurationSec } from '../utils/playback';

const STORAGE_KEY = 'zenith_queue_persist';
const POS_KEY = 'zenith_queue_pos';

type PersistedPos = { id: string; progress: number; wasPlaying: boolean; savedAt: number };

// po imporcie kopii okno się przeładowuje, a zapis przy zamykaniu nadpisałby kolejkę z kopii bieżącą
let frozen = false;
export function freezePersistedQueue() {
  frozen = true;
}

function readPos(): PersistedPos | null {
  try {
    const p = JSON.parse(localStorage.getItem(POS_KEY) || 'null') as PersistedPos | null;
    return p && typeof p.id === 'string' && Number.isFinite(p.progress) ? p : null;
  } catch {
    return null;
  }
}

// sama pozycja w trakcie grania, żeby co kilka sekund nie przepisywać kolejki z setkami utworów
export function savePersistedProgress(trackId: string, progress: number, wasPlaying: boolean) {
  if (frozen) return;
  try {
    const pos: PersistedPos = {
      id: trackId,
      progress: Math.max(0, progress),
      wasPlaying,
      savedAt: Date.now(),
    };
    localStorage.setItem(POS_KEY, JSON.stringify(pos));
  } catch {
    // brak miejsca: zostaje pozycja z ostatniego pełnego zapisu
  }
}

export interface PersistedQueue {
  queue: Track[];
  index: number;
  playingFrom: string | null;
  playingFromId?: string | null;
  progress: number;
  wasPlaying: boolean;
  savedAt: number;
  /** Kolejność sprzed tasowania (id), gdy losowanie było włączone. */
  shuffle?: string[];
}

export function loadPersistedQueue(): PersistedQueue | null {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return null;
    const data = JSON.parse(raw) as PersistedQueue;
    if (!Array.isArray(data.queue) || data.queue.length === 0) return null;
    const index = Number.isInteger(data.index) ? data.index : 0;
    const pos = readPos();
    const cur = data.queue[Math.max(0, Math.min(index, data.queue.length - 1))];
    if (pos && cur && pos.id === cur.id && pos.savedAt > (data.savedAt || 0)) {
      data.progress = pos.progress;
      data.wasPlaying = pos.wasPlaying;
      data.savedAt = pos.savedAt;
    }
    return {
      ...data,
      queue: data.queue.map((t) => {
        const durationSec = knownDurationSec(t);
        return {
          ...t,
          artist: tidyByline(String(t.artist || '')),
          ...(durationSec > 0 ? { durationSec } : {}),
        };
      }),
      index: Math.max(0, Math.min(index, data.queue.length - 1)),
      progress: Number.isFinite(data.progress) ? Math.max(0, data.progress) : 0,
      wasPlaying: Boolean(data.wasPlaying),
      shuffle: Array.isArray(data.shuffle)
        ? data.shuffle.filter((id) => typeof id === 'string')
        : undefined,
    };
  } catch {
    return null;
  }
}

export function savePersistedQueue(
  queue: Track[],
  index: number,
  playingFrom: string | null,
  progress = 0,
  wasPlaying = false,
  playingFromId: string | null = null,
  shuffleOrder: string[] | null = null
): boolean {
  if (frozen) return false;
  try {
    const LIMIT = 200;
    const safeIndex = Math.max(0, Math.min(index, queue.length - 1));
    const start =
      queue.length > LIMIT ? Math.max(0, Math.min(safeIndex - 20, queue.length - LIMIT)) : 0;
    const kept = queue.slice(start, start + LIMIT);
    const keptIds = new Set(kept.map((t) => t.id));
    const payload: PersistedQueue = {
      queue: kept,
      index: safeIndex - start,
      playingFrom,
      playingFromId,
      progress: Math.max(0, progress),
      wasPlaying,
      savedAt: Date.now(),
      ...(shuffleOrder ? { shuffle: shuffleOrder.filter((id) => keptIds.has(id)) } : {}),
    };
    localStorage.setItem(STORAGE_KEY, JSON.stringify(payload));
    return true;
  } catch {
    return false;
  }
}

export function clearPersistedQueue() {
  localStorage.removeItem(STORAGE_KEY);
  localStorage.removeItem(POS_KEY);
}

/** Kolejka sprzed tasowania z utworów, które przetrwały zapis; pusta lista nie ma czego przywracać. */
export function unshuffledOrder(queue: Track[], order: string[]): Track[] | null {
  const pos = new Map(order.map((id, i) => [id, i] as const));
  const list = queue.filter((t) => pos.has(t.id));
  return list.length ? list.sort((a, b) => pos.get(a.id)! - pos.get(b.id)!) : null;
}

export type QueueStart = 'last' | 'play' | 'pause';

const START_KEY = 'zenith_queue_start';

export function getQueueStart(): QueueStart {
  const v = localStorage.getItem(START_KEY);
  return v === 'play' || v === 'pause' ? v : 'last';
}

export function setQueueStart(v: QueueStart) {
  localStorage.setItem(START_KEY, v);
}

export function playOnStart(wasPlaying: boolean): boolean {
  const mode = getQueueStart();
  return mode === 'last' ? wasPlaying : mode === 'play';
}
