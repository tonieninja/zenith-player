// @vitest-environment jsdom
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import {
  CUSTOM_CSS_MAX,
  applyCustomCss,
  customCssOn,
  setCustomCss,
  setCustomCssOn,
  setupCustomCss,
  subscribeCustomCss,
} from '../utils/customCss';

const css = () =>
  [...document.adoptedStyleSheets]
    .flatMap((s) => [...s.cssRules])
    .map((r) => r.cssText)
    .join(' ');
const press = (init: KeyboardEventInit) =>
  window.dispatchEvent(new KeyboardEvent('keydown', { cancelable: true, ...init }));

describe('custom CSS', () => {
  beforeAll(() => setupCustomCss());
  beforeEach(() => {
    localStorage.clear();
    applyCustomCss();
  });

  it('adopts a sheet only once it is turned on, and empties it when turned off', () => {
    setCustomCss('.a { color: red; }');
    expect(document.adoptedStyleSheets).toHaveLength(0);
    setCustomCssOn(true);
    expect(css()).toBe('.a { color: red; }');
    setCustomCss('.a { color: blue; }');
    expect(document.adoptedStyleSheets).toHaveLength(1);
    expect(css()).toBe('.a { color: blue; }');
    setCustomCssOn(false);
    expect(css()).toBe('');
  });

  it('Ctrl+Shift+F12 turns it off and tells the settings view', () => {
    setCustomCss('body { display: none; }');
    setCustomCssOn(true);
    let heard = 0;
    const off = subscribeCustomCss(() => heard++);
    press({ key: 'F12', ctrlKey: true });
    press({ key: 'C', ctrlKey: true, shiftKey: true, altKey: true });
    expect(customCssOn()).toBe(true);
    press({ key: 'F12', ctrlKey: true, shiftKey: true });
    off();
    expect(customCssOn()).toBe(false);
    expect(css()).toBe('');
    expect(heard).toBe(1);
  });

  it('follows a change made in another window and caps the length', () => {
    localStorage.setItem('zenith_custom_css', '.b {}');
    localStorage.setItem('zenith_custom_css_on', '1');
    window.dispatchEvent(new StorageEvent('storage', { key: 'zenith_custom_css_on' }));
    expect(css()).toBe('.b { }');
    setCustomCss('x'.repeat(CUSTOM_CSS_MAX + 10));
    expect(localStorage.getItem('zenith_custom_css')).toHaveLength(CUSTOM_CSS_MAX);
  });
});
