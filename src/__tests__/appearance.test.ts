// @vitest-environment jsdom
import { beforeEach, expect, it, vi } from 'vitest';

const system = { matches: false, addEventListener: vi.fn() };
vi.stubGlobal('matchMedia', () => system);
const {
  applyAppearance,
  defaultColor,
  readColor,
  setColor,
  setFont,
  setGlass,
  setSkin,
  setSource,
  setSystemAccent,
  setTheme,
  setupAppearance,
} = await import('../utils/appearance');
const { readZoom, setZoom, stepZoom } = await import('../utils/zoom');

const root = document.documentElement;
const flag = () => localStorage.getItem('zenith_theme_light');

beforeEach(() => {
  localStorage.clear();
  system.matches = false;
  applyAppearance();
});

it('stays dark until the user picks something else', () => {
  expect(root.dataset.theme).toBeUndefined();
  system.matches = true;
  applyAppearance();
  expect(root.dataset.theme).toBeUndefined();
});

it('follows the system only when asked to, also when it changes while running', () => {
  setupAppearance();
  setTheme('system');
  expect(root.dataset.theme).toBeUndefined();
  system.matches = true;
  system.addEventListener.mock.calls.at(-1)![1]();
  expect(root.dataset.theme).toBe('light');
  // z tej flagi korzysta index.html i okno, zanim ruszy React
  expect(flag()).toBe('1');
  setTheme('dark');
  expect(root.dataset.theme).toBeUndefined();
  expect(flag()).toBe('0');
});

it('applies own colors and gives the defaults back', () => {
  setColor('primary', '#ff8800');
  setColor('secondary', '#00aa77');
  expect(root.style.getPropertyValue('--user-primary')).toBe('#ff8800');
  expect(root.style.getPropertyValue('--user-accent-2')).toBe('#00aa77');
  expect(root.style.getPropertyValue('--user-accent')).toBe('#47c29d');
  setColor('primary', null);
  setColor('secondary', null);
  expect(root.style.cssText).not.toContain('--user');
});

it('takes the accent from the system when asked to, and keeps the own color for later', () => {
  setColor('secondary', '#00aa77');
  setSystemAccent('#7aa2f7');
  expect(root.style.getPropertyValue('--user-accent-2')).toBe('#00aa77');
  setSource('system');
  expect(root.style.getPropertyValue('--user-accent-2')).toBe('#7aa2f7');
  setSystemAccent(null);
  expect(root.style.getPropertyValue('--user-accent-2')).toBe('#00aa77');
  setSource('own');
  expect(localStorage.getItem('zenith_color_source')).toBeNull();
});

it('paints the whole window in a chosen theme and leaves the own colors alone', () => {
  setColor('primary', '#ff8800');
  setSource('miku');
  expect(root.dataset.palette).toBe('miku');
  expect(root.style.getPropertyValue('--user-primary')).toBe('#39c5bb');
  setSource('own');
  expect(root.dataset.palette).toBeUndefined();
  expect(root.style.getPropertyValue('--user-primary')).toBe('#ff8800');
  localStorage.setItem('zenith_color_source', 'toString');
  applyAppearance();
  expect(root.dataset.palette).toBeUndefined();
});

it('uses the chosen font, without characters that could leave the quotes', () => {
  setFont('Comic "Sans"; } body { MS');
  expect(root.style.getPropertyValue('--user-font')).toBe('"Comic Sans  body  MS"');
  setFont(' ');
  expect(root.style.getPropertyValue('--user-font')).toBe('');
  expect(localStorage.getItem('zenith_font')).toBeNull();
});

it('makes the window see-through only on Windows', () => {
  void setGlass('mica');
  expect(root.dataset.glass).toBeUndefined();
  vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Windows NT 10.0)');
  applyAppearance();
  expect(root.dataset.glass).toBe('mica');
  void setGlass('off');
  expect(root.dataset.glass).toBeUndefined();
});

it('zooms by one step and stops at both ends', () => {
  stepZoom(1);
  expect(readZoom()).toBe(1.1);
  for (let i = 0; i < 9; i += 1) stepZoom(1);
  expect(readZoom()).toBe(1.5);
  for (let i = 0; i < 9; i += 1) stepZoom(-1);
  expect(readZoom()).toBe(0.8);
  setZoom(1);
  expect(localStorage.getItem('zenith_zoom')).toBeNull();
  localStorage.setItem('zenith_zoom', '40');
  expect(readZoom()).toBe(1);
});

it('ignores a broken color from an imported backup', () => {
  localStorage.setItem('zenith_color_primary', 'red;} body{display:none');
  expect(readColor('primary')).toBeNull();
  applyAppearance();
  expect(root.style.cssText).not.toContain('--user-primary');
});

it('marks the window with the chosen style and drops an unknown one', () => {
  setSkin('pixel');
  expect(root.dataset.skin).toBe('pixel');
  setSkin('zenith');
  expect(root.dataset.skin).toBeUndefined();
  expect(localStorage.getItem('zenith_skin')).toBeNull();
  localStorage.setItem('zenith_skin', 'winamp');
  applyAppearance();
  expect(root.dataset.skin).toBeUndefined();
});

it('shows the default button color of the current theme', () => {
  expect(defaultColor('primary')).toBe('#ffffff');
  setTheme('light');
  expect(defaultColor('primary')).toBe('#161a29');
  const css = document.createElement('style');
  css.textContent =
    ":root[data-skin='contrast'] { --skin-primary: #000; --skin-accent-2: #fa2d48 }";
  document.head.append(css);
  setSkin('contrast');
  expect(defaultColor('primary')).toBe('#000000');
  expect(defaultColor('secondary')).toBe('#fa2d48');
  css.remove();
});
