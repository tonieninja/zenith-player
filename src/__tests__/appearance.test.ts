// @vitest-environment jsdom
import { beforeEach, expect, it, vi } from 'vitest';

const system = { matches: false, addEventListener: vi.fn() };
vi.stubGlobal('matchMedia', () => system);
const {
  applyAppearance,
  defaultColor,
  readColor,
  setColor,
  setSource,
  setSystemAccent,
  setTheme,
  setupAppearance,
} = await import('../utils/appearance');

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

it('ignores a broken color from an imported backup', () => {
  localStorage.setItem('zenith_color_primary', 'red;} body{display:none');
  expect(readColor('primary')).toBeNull();
  applyAppearance();
  expect(root.style.cssText).not.toContain('--user-primary');
});

it('shows the default button color of the current theme', () => {
  expect(defaultColor('primary')).toBe('#ffffff');
  setTheme('light');
  expect(defaultColor('primary')).toBe('#161a29');
});
