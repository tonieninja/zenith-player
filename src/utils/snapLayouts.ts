import { invoke } from '@tauri-apps/api/core';

// tyle mniej więcej Windows 11 czeka nad prawdziwym przyciskiem, zanim pokaże Snap Layouts
export const SNAP_HOVER_MS = 600;

let timer: ReturnType<typeof setTimeout> | undefined;

export function snapHoverStart(ua = navigator.userAgent) {
  if (!/\bWindows\b/.test(ua)) return;
  clearTimeout(timer);
  timer = setTimeout(() => void invoke('snap_layouts').catch(() => undefined), SNAP_HOVER_MS);
}

export function snapHoverEnd() {
  clearTimeout(timer);
  timer = undefined;
}
