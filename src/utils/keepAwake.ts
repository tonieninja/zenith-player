import { storedFlag } from '../lyrics/flag';

export const keepAwake = storedFlag('zenith_keep_awake');

export const keepAwakeSupported = () => 'wakeLock' in navigator;

let lock: WakeLockSentinel | null = null;
let pending = false;
let want = false;

/** Trzyma ekran włączony, gdy gra muzyka; przeglądarka sama zdejmuje blokadę, gdy okno znika z widoku. */
export function syncKeepAwake(on: boolean, playing: boolean) {
  want = on && playing && keepAwakeSupported();
  if (!want) {
    void lock?.release().catch(() => undefined);
    lock = null;
    return;
  }
  if (lock || pending || document.visibilityState !== 'visible') return;
  pending = true;
  navigator.wakeLock
    .request('screen')
    .then((l) => {
      if (!want) return void l.release().catch(() => undefined);
      lock = l;
      l.addEventListener('release', () => {
        if (lock === l) lock = null;
      });
    })
    .catch(() => undefined)
    .finally(() => {
      pending = false;
    });
}
