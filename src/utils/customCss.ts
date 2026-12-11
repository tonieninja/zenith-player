const KEY = 'zenith_custom_css';
const ON_KEY = 'zenith_custom_css_on';
export const CUSTOM_CSS_MAX = 100_000;

const listeners = new Set<() => void>();
let sheet: CSSStyleSheet | null = null;

export const customCssOn = () => localStorage.getItem(ON_KEY) === '1';
export const customCssText = () => localStorage.getItem(KEY) ?? '';

export function subscribeCustomCss(l: () => void) {
  listeners.add(l);
  return () => void listeners.delete(l);
}

// Tauri dokleja nonce do style-src, więc wstawiony <style> jest blokowany; arkusz z CSSOM nie podlega tej blokadzie
// i w kaskadzie stoi po wszystkich arkuszach dokumentu
export function applyCustomCss() {
  const css = customCssOn() ? customCssText() : '';
  if (!sheet) {
    if (!css) return;
    sheet = new CSSStyleSheet();
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
  }
  sheet.replaceSync(css);
}

function changed() {
  applyCustomCss();
  listeners.forEach((l) => l());
}

export function setCustomCssOn(on: boolean) {
  localStorage.setItem(ON_KEY, on ? '1' : '0');
  changed();
}

export function setCustomCss(css: string) {
  localStorage.setItem(KEY, css.slice(0, CUSTOM_CSS_MAX));
  changed();
}

/** Ctrl+Shift+F12 wyłącza własny CSS także wtedy, gdy przez niego nie widać już ustawień. */
export function setupCustomCss() {
  applyCustomCss();
  window.addEventListener('storage', (e) => {
    if (e.key === KEY || e.key === ON_KEY) changed();
  });
  window.addEventListener(
    'keydown',
    (e) => {
      if (!e.ctrlKey || !e.shiftKey || e.key !== 'F12' || !customCssOn()) return;
      e.preventDefault();
      setCustomCssOn(false);
    },
    true
  );
}
