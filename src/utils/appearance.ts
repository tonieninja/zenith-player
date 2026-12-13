import { paletteOf, type PaletteId } from './palettes';
import { flushPrefs } from './prefsMirror';

export type Theme = 'dark' | 'light' | 'system';
export type ColorKind = 'primary' | 'secondary';
export type ColorSource = 'own' | 'cover' | 'system' | PaletteId;

const THEME = 'zenith_theme';
// wynik razem z „jak w systemie”: czyta go wstawka w index.html i okno budowane w Ruście, zanim ruszy ten moduł
const LIGHT = 'zenith_theme_light';
const COLOR: Record<ColorKind, string> = {
  primary: 'zenith_color_primary',
  secondary: 'zenith_color_secondary',
};
const SOURCE = 'zenith_color_source';
// ostatni kolor systemu: okna pomocnicze nie mogą o niego pytać, a przy starcie ma być od pierwszej klatki
const SYSTEM_ACCENT = 'zenith_system_accent';
const GLASS = 'zenith_glass';
const SKIN = 'zenith_skin';
const FONT = 'zenith_font';
const APP_ICON = 'zenith_app_icon';
export const DEFAULT_SECONDARY = '#4d8cff';

const system = () =>
  typeof matchMedia === 'function' ? matchMedia('(prefers-color-scheme: light)') : null;

export function readTheme(): Theme {
  const v = localStorage.getItem(THEME);
  return v === 'light' || v === 'system' ? v : 'dark';
}

const storedHex = (key: string) => {
  const v = localStorage.getItem(key);
  return v && /^#[0-9a-f]{6}$/i.test(v) ? v : null;
};

export const readColor = (kind: ColorKind) => storedHex(COLOR[kind]);

// klucze trafiają do data-skin, a reguły leżą w src/skins
export const SKINS = ['coral', 'fjord', 'pixel', 'contrast'] as const;
export type Skin = 'zenith' | (typeof SKINS)[number];
export const readSkin = (): Skin => SKINS.find((s) => s === localStorage.getItem(SKIN)) ?? 'zenith';

export type Glass = 'off' | 'mica' | 'acrylic';
export const onWindows = () => /\bWindows\b/.test(navigator.userAgent);

/** Materiał za oknem rysuje tylko Windows, więc ustawienie z kopii zapasowej gdzie indziej nic nie znaczy. */
export function readGlass(): Glass {
  const v = localStorage.getItem(GLASS);
  return onWindows() && (v === 'mica' || v === 'acrylic') ? v : 'off';
}

// nazwa trafia do arkusza, więc bez cudzysłowów i innych znaków, które zamykałyby napis
export const readFont = () =>
  (localStorage.getItem(FONT) ?? '')
    .replace(/[^\p{L}\p{N} .+&_-]/gu, '')
    .trim()
    .slice(0, 80);

/** Czcionka całego okna; lista zapasowa z arkusza zostaje za nią. */
export function applyFont() {
  const font = readFont();
  setVar('--user-font', font ? `"${font}"` : null);
}

export function readSource(): ColorSource {
  const v = localStorage.getItem(SOURCE);
  return v === 'cover' || v === 'system' || (v && paletteOf(v)) ? (v as ColorSource) : 'own';
}

const isLight = () => {
  const theme = readTheme();
  return theme === 'light' || (theme === 'system' && !!system()?.matches);
};

/** Domyślny kolor zależy od stylu i motywu: w zwykłym przyciski są białe na ciemnym, prawie czarne na jasnym. */
export function defaultColor(kind: ColorKind) {
  const name = kind === 'primary' ? '--skin-primary' : '--skin-accent-2';
  const hex = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  // pole wyboru koloru przyjmuje tylko sześć cyfr, a arkusz po zbudowaniu ma skróty
  if (/^#[0-9a-f]{3}$/i.test(hex)) return hex.replace(/[0-9a-f]/gi, '$&$&');
  if (/^#[0-9a-f]{6}$/i.test(hex)) return hex;
  return kind === 'secondary' ? DEFAULT_SECONDARY : isLight() ? '#161a29' : '#ffffff';
}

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

const SURFACES = ['--bg', '--bg-low', '--bar', '--raised', '--raised-2'];
let coverTint: string | null = null;

const hslParts = (hex: string) => {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255) as [
    number,
    number,
    number,
  ];
  const max = Math.max(r, g, b);
  const d = max - Math.min(r, g, b);
  const l = max - d / 2;
  if (!d) return { h: 0, s: 0 };
  const h = max === r ? (g - b) / d + 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return { h: (h * 60) % 360, s: d / (1 - Math.abs(2 * l - 1)) };
};

const luminance = (rgb: number[]) =>
  rgb
    .map((v) => (v <= 10 ? v / 3295 : ((v / 255 + 0.055) / 1.055) ** 2.4))
    .reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i]!, 0);

/** Barwa dla jednej powierzchni; światło zostaje prawie takie jak było, więc tekst zostaje czytelny. */
export function tintSurface(surface: string, tint: string, light: boolean) {
  const { h, s } = hslParts(tint);
  const rgb = surface.trim().split(/\s+/).map(Number);
  const at = (l: number) => {
    const a = Math.min(s, 1) * 0.8 * Math.min(l, 1 - l);
    return [0, 8, 4].map((n) => {
      const k = (n + h / 30) % 12;
      return Math.round(255 * (l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1))));
    });
  };
  // przy samej czerni i bieli nie ma miejsca na barwę
  let l = (Math.max(...rgb) + Math.min(...rgb)) / 510 + (light ? -0.02 : 0.02);
  // zieleń o tej samej jasności HSL świeci kilka razy mocniej niż błękit
  const was = luminance(rgb);
  if (light) while (l < 1 && luminance(at(l)) < was * 0.96) l += 0.004;
  else while (l > 0.02 && luminance(at(l)) > Math.max(was, 0.004)) l -= 0.004;
  return at(l).join(' ');
}

function paintSurfaces(light: boolean) {
  const source = readSource();
  const tint =
    coverTint ??
    (source === 'system' ? storedHex(SYSTEM_ACCENT) : (paletteOf(source)?.tint ?? null));
  const { style } = document.documentElement;
  for (const name of SURFACES) style.removeProperty(name);
  if (!tint) return;
  const base = getComputedStyle(document.documentElement);
  const tinted = SURFACES.map((name) => tintSurface(base.getPropertyValue(name), tint, light));
  SURFACES.forEach((name, i) => style.setProperty(name, tinted[i]!));
}

/** Kolor okładki na całym oknie; null oddaje powierzchnie motywowi albo kolorowi systemu. */
export function tintWindow(hex: string | null) {
  if (hex === coverTint) return;
  coverTint = hex;
  paintSurfaces(isLight());
}

export function applyAppearance() {
  const light = isLight();
  if (light) document.documentElement.dataset.theme = 'light';
  else delete document.documentElement.dataset.theme;
  const skin = readSkin();
  if (skin === 'zenith') delete document.documentElement.dataset.skin;
  else document.documentElement.dataset.skin = skin;
  const source = readSource();
  const palette = paletteOf(source);
  if (palette) document.documentElement.dataset.palette = source;
  else delete document.documentElement.dataset.palette;
  const secondary =
    palette?.accent ??
    ((source === 'system' && storedHex(SYSTEM_ACCENT)) || readColor('secondary'));
  const glass = readGlass();
  if (glass === 'off') delete document.documentElement.dataset.glass;
  else document.documentElement.dataset.glass = glass;
  applyFont();
  setVar('--user-primary', palette?.primary ?? readColor('primary'));
  setVar('--user-accent', secondary && lighten(secondary));
  setVar('--user-accent-2', secondary);
  paintSurfaces(light);
  if ((localStorage.getItem(LIGHT) === '1') !== light)
    localStorage.setItem(LIGHT, light ? '1' : '0');
}

export function setTheme(theme: Theme) {
  localStorage.setItem(THEME, theme);
  applyAppearance();
}

export function setSkin(skin: Skin) {
  if (skin === 'zenith') localStorage.removeItem(SKIN);
  else localStorage.setItem(SKIN, skin);
  applyAppearance();
}

export function setColor(kind: ColorKind, hex: string | null) {
  if (hex) localStorage.setItem(COLOR[kind], hex);
  else localStorage.removeItem(COLOR[kind]);
  applyAppearance();
}

export function setFont(name: string) {
  if (name.trim()) localStorage.setItem(FONT, name.trim());
  else localStorage.removeItem(FONT);
  applyFont();
}

export const readAppIcon = () => localStorage.getItem(APP_ICON);

/** Obraz PNG jako adres data:, a null to znowu logo Zenitha. Ikony okna i zasobnika zmienia Rust. */
export function setAppIcon(png: string | null) {
  if (png) localStorage.setItem(APP_ICON, png);
  else localStorage.removeItem(APP_ICON);
  void flushPrefs();
}

/** Tło okna kładzie system, a o zmianie wie z bazy, więc zapis idzie tam od razu. */
export function setGlass(glass: Glass) {
  if (glass === 'off') localStorage.removeItem(GLASS);
  else localStorage.setItem(GLASS, glass);
  applyAppearance();
  return flushPrefs();
}

const sourceSubs = new Set<() => void>();
export const onSource = (f: () => void) => {
  sourceSubs.add(f);
  return () => void sourceSubs.delete(f);
};

export function setSource(source: ColorSource) {
  if (source === 'own') localStorage.removeItem(SOURCE);
  else localStorage.setItem(SOURCE, source);
  applyAppearance();
  sourceSubs.forEach((f) => f());
}

export function setSystemAccent(hex: string | null) {
  if (hex === storedHex(SYSTEM_ACCENT)) return;
  if (hex) localStorage.setItem(SYSTEM_ACCENT, hex);
  else localStorage.removeItem(SYSTEM_ACCENT);
  applyAppearance();
}

/** Nakłada wygląd i pilnuje zmian: motywu w systemie oraz ustawień zmienionych w innym oknie. */
export function setupAppearance() {
  applyAppearance();
  system()?.addEventListener('change', applyAppearance);
  const keys = [THEME, SKIN, SOURCE, SYSTEM_ACCENT, FONT, ...Object.values(COLOR)];
  window.addEventListener('storage', (e) => {
    if (e.key && keys.includes(e.key)) applyAppearance();
  });
}
