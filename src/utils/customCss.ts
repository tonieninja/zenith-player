const KEY = 'zenith_custom_css';
const ON_KEY = 'zenith_custom_css_on';
const ID = 'zenith-custom-css';
export const CUSTOM_CSS_MAX = 100_000;

const listeners = new Set<() => void>();

export const customCssOn = () => localStorage.getItem(ON_KEY) === '1';
export const customCssText = () => localStorage.getItem(KEY) ?? '';

export function subscribeCustomCss(l: () => void) {
  listeners.add(l);
  return () => void listeners.delete(l);
}

// arkusz na końcu body wygrywa z arkuszami aplikacji, także z tymi, które Vite doładuje później w head
export function applyCustomCss() {
  const css = customCssOn() ? customCssText() : '';
  let el = document.getElementById(ID);
  if (!el) {
    if (!css) return;
    el = document.createElement('style');
    el.id = ID;
    document.body.append(el);
  }
  el.textContent = css;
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
