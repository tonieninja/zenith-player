export type Theme = 'dark' | 'light' | 'system';
export type ColorKind = 'primary' | 'secondary';

const THEME = 'zenith_theme';
// wynik razem z „jak w systemie”: czyta go wstawka w index.html i okno budowane w Ruście, zanim ruszy ten moduł
const LIGHT = 'zenith_theme_light';
const COLOR: Record<ColorKind, string> = {
  primary: 'zenith_color_primary',
  secondary: 'zenith_color_secondary',
};
export const DEFAULT_SECONDARY = '#4d8cff';

const system =
  typeof matchMedia === 'function' ? matchMedia('(prefers-color-scheme: light)') : null;

export function readTheme(): Theme {
  const v = localStorage.getItem(THEME);
  return v === 'light' || v === 'system' ? v : 'dark';
}

export function readColor(kind: ColorKind): string | null {
  const v = localStorage.getItem(COLOR[kind]);
  return v && /^#[0-9a-f]{6}$/i.test(v) ? v : null;
}

const isLight = () => {
  const theme = readTheme();
  return theme === 'light' || (theme === 'system' && !!system?.matches);
};

/** Domyślny kolor przycisków zależy od motywu: biały na ciemnym, prawie czarny na jasnym. */
export const defaultColor = (kind: ColorKind) =>
  kind === 'secondary' ? DEFAULT_SECONDARY : isLight() ? '#161a29' : '#ffffff';

function setVar(name: string, value: string | null) {
  const { style } = document.documentElement;
  if (value) style.setProperty(name, value);
  else style.removeProperty(name);
}

// gotowy kolor zamiast color-mix w zmiennej, bo tę samą wartość bierze płótno karty do udostępniania
const lighten = (hex: string) =>
  `#${[1, 3, 5]
    .map((i) => Math.round(parseInt(hex.slice(i, i + 2), 16) * 0.72 + 255 * 0.28))
    .map((n) => n.toString(16).padStart(2, '0'))
    .join('')}`;

export function applyAppearance() {
  const light = isLight();
  if (light) document.documentElement.dataset.theme = 'light';
  else delete document.documentElement.dataset.theme;
  const secondary = readColor('secondary');
  setVar('--user-primary', readColor('primary'));
  setVar('--user-accent', secondary && lighten(secondary));
  setVar('--user-accent-2', secondary);
  if ((localStorage.getItem(LIGHT) === '1') !== light)
    localStorage.setItem(LIGHT, light ? '1' : '0');
}

export function setTheme(theme: Theme) {
  localStorage.setItem(THEME, theme);
  applyAppearance();
}

export function setColor(kind: ColorKind, hex: string | null) {
  if (hex) localStorage.setItem(COLOR[kind], hex);
  else localStorage.removeItem(COLOR[kind]);
  applyAppearance();
}

/** Nakłada wygląd i pilnuje zmian: motywu w systemie oraz ustawień zmienionych w innym oknie. */
export function setupAppearance() {
  applyAppearance();
  system?.addEventListener('change', applyAppearance);
  const keys = [THEME, ...Object.values(COLOR)];
  window.addEventListener('storage', (e) => {
    if (e.key && keys.includes(e.key)) applyAppearance();
  });
}
