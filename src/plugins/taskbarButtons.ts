import { invoke } from '@tauri-apps/api/core';
import { currentT } from '../i18n';
import { ZenithPlugin } from './types';

let on = false;
let playing = false;
let sent = '';

function push() {
  const t = currentT();
  void invoke('thumbbar_update', {
    on,
    playing,
    tips: [t.previousTrack, t.play, t.pause, t.nextTrack, t.taskbarPaused],
    jump: [t.trayPlayPause, t.trayNext, t.trayPrev],
  }).catch(() => undefined);
}

// pasek na ikonie ma sekundową rozdzielczość, więc do Rusta idzie tylko zmiana pełnej sekundy
function progress(position: number, duration: number) {
  const total = Number.isFinite(duration) && duration > 0 ? Math.round(duration) : 0;
  const done = total ? Math.min(total, Math.max(0, Math.floor(position))) : 0;
  const key = `${done}/${total}`;
  if (key === sent) return;
  sent = key;
  void invoke('thumbbar_progress', { done, total }).catch(() => undefined);
}

export const taskbarButtonsPlugin: ZenithPlugin = {
  id: 'taskbar-buttons',
  name: 'Taskbar buttons',
  category: 'control',
  description:
    'Previous, play/pause and next under the window preview, song progress and a pause badge on the taskbar icon, and the same controls in its right-click menu.',
  defaultEnabled: true,
  platforms: ['windows'],
  onEnable() {
    on = true;
    push();
  },
  onDisable() {
    on = false;
    sent = '';
    push();
  },
  onPlayStateChange(isPlaying) {
    playing = isPlaying;
    if (on) push();
  },
  onProgress(position, duration) {
    progress(position, duration);
  },
  onTrackChange(info) {
    if (!info) progress(0, 0);
  },
};
