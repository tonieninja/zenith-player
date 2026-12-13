import { invoke } from '@tauri-apps/api/core';
import type { ZenithPlugin } from './types';

export const clearPlayHistory = () => invoke<number>('db_clear_plays');

export const playHistoryPlugin: ZenithPlugin = {
  id: 'play-history',
  name: 'Listening history',
  description:
    'Saves what you play, only on this computer. The Recap and your recommendations are built from it.',
  defaultEnabled: true,
};
