import { NowPlayingInfo, ZenithPlugin } from './types';

const STORAGE_KEY = 'zenith_listen_stats';
const MAX_TRACK_ENTRIES = 200;

export interface ListenStats {
  totalSeconds: number;
  trackPlays: Record<string, number>;
  sessions: number;
}

export function getListenStats(): ListenStats {
  const empty = (): ListenStats => ({ totalSeconds: 0, trackPlays: {}, sessions: 0 });
  try {
    const raw = JSON.parse(localStorage.getItem(STORAGE_KEY) || 'null');
    if (!raw || typeof raw !== 'object') return empty();
    const trackPlays: Record<string, number> = {};
    if (raw.trackPlays && typeof raw.trackPlays === 'object') {
      for (const [k, v] of Object.entries(raw.trackPlays)) {
        if (typeof v === 'number' && Number.isFinite(v) && v > 0) trackPlays[k] = v;
      }
    }
    return {
      totalSeconds: Number.isFinite(raw.totalSeconds) ? Math.max(0, raw.totalSeconds) : 0,
      trackPlays,
      sessions: Number.isFinite(raw.sessions) ? Math.max(0, Math.floor(raw.sessions)) : 0,
    };
  } catch {
    return empty();
  }
}

// cięcie do 3/4 limitu zostawia nowym utworom miejsce; przy cięciu do pełna wypadałyby od razu z 0,25 min
function pruneTrackPlays(trackPlays: Record<string, number>) {
  const entries = Object.entries(trackPlays);
  if (entries.length <= MAX_TRACK_ENTRIES) return trackPlays;
  entries.sort((a, b) => b[1] - a[1]);
  return Object.fromEntries(entries.slice(0, Math.floor(MAX_TRACK_ENTRIES * 0.75)));
}

function saveStats(stats: ListenStats): boolean {
  try {
    stats.trackPlays = pruneTrackPlays(stats.trackPlays);
    localStorage.setItem(STORAGE_KEY, JSON.stringify(stats));
    return true;
  } catch {
    return false;
  }
}

let activeId: string | null = null;
let playingSince = 0;
let flushTimer: number | undefined;
let enabled = true;
let countedId: string | null = null;

function flush() {
  if (!activeId || !playingSince) return;
  const now = Date.now();
  const delta = (now - playingSince) / 1000;
  playingSince = now;
  if (delta <= 0 || delta > 120) return;
  const stats = getListenStats();
  stats.totalSeconds += delta;
  stats.trackPlays[activeId] = (stats.trackPlays[activeId] || 0) + delta / 60;
  saveStats(stats);
}

function startClock() {
  if (!enabled || !activeId) return;
  if (!playingSince) playingSince = Date.now();
  if (flushTimer === undefined) flushTimer = window.setInterval(flush, 15000);
}

function stopClock() {
  flush();
  playingSince = 0;
  if (flushTimer !== undefined) {
    window.clearInterval(flushTimer);
    flushTimer = undefined;
  }
}

function markStarted() {
  if (activeId && countedId !== activeId) {
    countedId = activeId;
    const stats = getListenStats();
    stats.sessions += 1;
    saveStats(stats);
  }
  startClock();
}

/** Czas słuchania naliczony przez Rusta, gdy okna nie było; bieżący utwór ma już policzoną sesję. */
export function applyListenDelta(
  d: { totalSeconds?: number; trackMinutes?: Record<string, number>; sessions?: number } | null,
  currentId: string | null
) {
  if (currentId) countedId = currentId;
  if (!d || !enabled) return;
  const stats = getListenStats();
  if (Number.isFinite(d.totalSeconds) && d.totalSeconds! > 0) stats.totalSeconds += d.totalSeconds!;
  for (const [id, m] of Object.entries(d.trackMinutes ?? {})) {
    if (Number.isFinite(m) && m > 0) stats.trackPlays[id] = (stats.trackPlays[id] || 0) + m;
  }
  if (Number.isFinite(d.sessions) && d.sessions! > 0) stats.sessions += Math.floor(d.sessions!);
  saveStats(stats);
}

export function resetListenStats() {
  localStorage.removeItem(STORAGE_KEY);
}

export const statsTrackerPlugin: ZenithPlugin = {
  id: 'stats-tracker',
  name: 'Listening stats',
  category: 'interface',
  description: 'Tracks total listening time and per-track play counts in the background.',
  defaultEnabled: false,
  onEnable() {
    enabled = true;
  },
  onDisable() {
    stopClock();
    enabled = false;
  },
  onTrackChange(info: NowPlayingInfo | null) {
    stopClock();
    activeId = info?.id ?? null;
    if (info?.isPlaying) markStarted();
  },
  onPlayStateChange(isPlaying) {
    if (isPlaying) markStarted();
    else stopClock();
  },
};
