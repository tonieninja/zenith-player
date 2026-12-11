import { invoke } from '@tauri-apps/api/core';
import { ZenithPlugin } from './types';

export const TRAY_CLOSE_ASKED = 'zenith_tray_close_asked';

export async function syncCloseToTray(enabled: boolean): Promise<boolean> {
  // pierwsze zamknięcie okna pyta raz, czy chować do zasobnika, zamiast robić to bez słowa
  const ask = localStorage.getItem(TRAY_CLOSE_ASKED) !== '1';
  try {
    return await invoke<boolean>('set_close_to_tray', { enabled, ask });
  } catch {
    return false;
  }
}

export const systemTrayPlugin: ZenithPlugin = {
  id: 'system-tray',
  name: 'System tray',
  category: 'interface',
  description:
    'Closing the window keeps Zenith playing in the tray; its menu shows the track and has playback and Favorites controls.',
  defaultEnabled: true,
  core: 'toggle',
  onEnable() {
    void syncCloseToTray(true);
  },
  onDisable() {
    void syncCloseToTray(false);
  },
};
