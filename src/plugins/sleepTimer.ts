import { ZenithPlugin } from './types';

export const SLEEP_TIMER_OPTIONS = [15, 30, 45, 60, 90] as const;

export type Sleep = { kind: 'time'; endsAt: number } | { kind: 'track' } | { kind: 'queue' } | null;

let sleep: Sleep = null;
let timer: ReturnType<typeof setTimeout> | null = null;
let onExpire: (() => void) | null = null;
const listeners = new Set<() => void>();

export function getSleep(): Sleep {
  return sleep;
}

export function subscribeSleep(fn: () => void): () => void {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
}

export function registerSleepTimerCallback(cb: () => void) {
  onExpire = cb;
}

/** Jednorazowy: wygaśnięcie albo koniec utworu czy kolejki go zdejmuje i nic nie uzbraja go od nowa. */
export function setSleep(next: Sleep) {
  if (timer) clearTimeout(timer);
  timer = null;
  sleep = next?.kind === 'time' && !(next.endsAt > Date.now()) ? null : next;
  if (sleep?.kind === 'time') {
    timer = setTimeout(() => {
      setSleep(null);
      onExpire?.();
    }, sleep.endsAt - Date.now());
  }
  for (const fn of listeners) fn();
}

export function sleepInMinutes(mins: number) {
  setSleep(mins > 0 ? { kind: 'time', endsAt: Date.now() + mins * 60_000 } : null);
}

/** Bez zdejmowania: crossfade ani gapless nie mogą zacząć następnego utworu, gdy tu trzeba stanąć. */
export function sleepHolds(atQueueEnd: boolean): boolean {
  return sleep?.kind === 'track' || (sleep?.kind === 'queue' && atQueueEnd);
}

/** Koniec utworu: true, gdy odtwarzanie ma tu stanąć; licznik wtedy znika. */
export function sleepStopsHere(atQueueEnd: boolean): boolean {
  if (!sleepHolds(atQueueEnd)) return false;
  setSleep(null);
  return true;
}

export function sleepSecondsLeft(): number {
  return sleep?.kind === 'time' ? Math.max(0, Math.ceil((sleep.endsAt - Date.now()) / 1000)) : 0;
}

export const sleepTimerPlugin: ZenithPlugin = {
  id: 'sleep-timer',
  name: 'Sleep timer',
  category: 'playback',
  description:
    'A moon button in the player bar stops the music after a set time, after this track or when the queue ends.',
  defaultEnabled: true,
  onDisable() {
    // bez przycisku nie byłoby widać, że coś odlicza
    setSleep(null);
  },
};
