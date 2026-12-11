import { invoke } from '@tauri-apps/api/core';

// wtyczki, które w prywatnej sesji milkną: odsłuchy nie trafiają do historii, statystyk ani poza aplikację
export const PRIVATE_SILENCED = new Set([
  'lastfm-scrobbler',
  'listenbrainz-scrobbler',
  'ytm-history',
  'webhook',
  'discord-rpc',
  'stats-tracker',
]);

let on = false;
const listeners = new Set<() => void>();

export function isPrivate(): boolean {
  return on;
}

export function subscribePrivate(fn: () => void): () => void {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
}

/** Stan trzyma Rust, bo zasobnik przełącza go także bez okna; `fromRust` tylko odświeża kopię w oknie. */
export function setPrivate(next: boolean, fromRust = false) {
  if (!fromRust) void invoke('set_private_session', { on: next }).catch(() => undefined);
  if (next === on) return;
  on = next;
  for (const fn of listeners) fn();
}
