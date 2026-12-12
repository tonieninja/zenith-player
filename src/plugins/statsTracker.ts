import { NowPlayingInfo, ZenithPlugin } from './types';

const STORAGE_KEY = 'zenith_listen_stats';

export interface ListenStats {
  totalSeconds: number;
  sessions: number;
}

export function getListenStats(): ListenStats {
  const empty = (): ListenStats => ({ totalSeconds: 0, sessions: 0 });
  try {
    const raw = JSON.parse(localStorage.getItem(STORAGE_KEY) || 'null');
    if (!raw || typeof raw !== 'object') return empty();
    // starsze wersje trzymały tu też minuty każdego utworu; pole wypada przy pierwszym zapisie
    return {
      totalSeconds: Number.isFinite(raw.totalSeconds) ? Math.max(0, raw.totalSeconds) : 0,
      sessions: Number.isFinite(raw.sessions) ? Math.max(0, Math.floor(raw.sessions)) : 0,
    };
  } catch {
    return empty();
  }
}

function saveStats(stats: ListenStats): boolean {
  try {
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

export function flushListenStats() {
  if (!activeId || !playingSince) return;
  const now = Date.now();
  const delta = (now - playingSince) / 1000;
  playingSince = now;
  if (delta <= 0 || delta > 120) return;
  const stats = getListenStats();
  stats.totalSeconds += delta;
  saveStats(stats);
}

function startClock() {
  if (!enabled || !activeId) return;
  if (!playingSince) playingSince = Date.now();
  if (flushTimer === undefined) flushTimer = window.setInterval(flushListenStats, 15000);
}

function stopClock() {
  flushListenStats();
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
  d: { totalSeconds?: number; sessions?: number } | null,
  currentId: string | null
) {
  if (currentId) countedId = currentId;
  if (!d || !enabled) return;
  const stats = getListenStats();
  if (Number.isFinite(d.totalSeconds) && d.totalSeconds! > 0) stats.totalSeconds += d.totalSeconds!;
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
  description: 'Shows total listening time and the number of tracks played.',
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
