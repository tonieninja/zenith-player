import { storedFlag, type StoredFlag } from '../lyrics/flag';
import type { LoopMode } from '../types/views';
import { ZenithPlugin } from './types';

export type RememberItem = 'queue' | 'shuffle' | 'loop' | 'volume' | 'muted' | 'remaining';

export const rememberFlags: Record<RememberItem, StoredFlag> = {
  queue: storedFlag('zenith_remember_queue', () => true),
  shuffle: storedFlag('zenith_remember_shuffle', () => true),
  loop: storedFlag('zenith_remember_loop', () => true),
  // stała głośność sprzed 4.10.2 znaczyła „nie pamiętaj”, więc tak zostaje
  volume: storedFlag(
    'zenith_remember_volume',
    () => localStorage.getItem('zenith_volume_fixed_on') !== '1'
  ),
  // wyciszenie po starcie wygląda jak awaria, dlatego domyślnie się go nie pamięta
  muted: storedFlag('zenith_remember_muted'),
  remaining: storedFlag('zenith_remember_remaining', () => true),
};

export const remembers = (item: RememberItem) => rememberFlags[item].get();

const LOOP_KEY = 'zenith_loop_mode';
const MUTED_KEY = 'zenith_muted';
const REMAINING_KEY = 'zenith_show_remaining';

// stan przycisków zapisuje się zawsze, żeby włączona później opcja przywróciła ostatni, a nie dawny
function saveFlag(key: string, value: string) {
  if (localStorage.getItem(key) !== value) localStorage.setItem(key, value);
}

export function startupLoopMode(): LoopMode {
  const v = localStorage.getItem(LOOP_KEY);
  return remembers('loop') && (v === 'all' || v === 'one') ? v : 'off';
}

export const saveLoopMode = (m: LoopMode) => saveFlag(LOOP_KEY, m);

export const startupMuted = () => remembers('muted') && localStorage.getItem(MUTED_KEY) === '1';

export const saveMuted = (m: boolean) => saveFlag(MUTED_KEY, m ? '1' : '0');

export const startupShowRemaining = () =>
  remembers('remaining') && localStorage.getItem(REMAINING_KEY) === '1';

export const saveShowRemaining = (on: boolean) => saveFlag(REMAINING_KEY, on ? '1' : '0');

export const rememberSessionPlugin: ZenithPlugin = {
  id: 'remember-session',
  name: 'Remember player state',
  category: 'playback',
  description: 'Brings back your queue, shuffle, repeat and volume when you reopen Zenith.',
  defaultEnabled: true,
  core: 'always',
};
