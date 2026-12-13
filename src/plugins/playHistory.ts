import { invoke } from '@tauri-apps/api/core';
import { ownPlaysReset } from '../utils/ownPlays';
import type { ZenithPlugin } from './types';

export const clearPlayHistory = () => invoke<number>('db_clear_plays').finally(ownPlaysReset);

type Imported = { found: number; added: number; from: number | null; to: number | null };

/** null, gdy okno wyboru pliku zamknięto. */
export const importTakeout = () => invoke<Imported | null>('takeout_import').finally(ownPlaysReset);

export const playHistoryPlugin: ZenithPlugin = {
  id: 'play-history',
  name: 'Listening history',
  description:
    'Saves what you play, only on this computer. The Recap and your recommendations are built from it.',
  defaultEnabled: true,
};
