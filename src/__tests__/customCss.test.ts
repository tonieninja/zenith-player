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

const sheet = () => document.getElementById('zenith-custom-css');
const press = (init: KeyboardEventInit) =>
  window.dispatchEvent(new KeyboardEvent('keydown', { cancelable: true, ...init }));

describe('custom CSS', () => {
  beforeAll(() => setupCustomCss());
  beforeEach(() => {
    localStorage.clear();
    applyCustomCss();
    document.body.replaceChildren();
  });

  it('adds nothing until it is turned on, then sits last in the body', () => {
    setCustomCss('.a { color: red; }');
    expect(sheet()).toBeNull();
    document.body.append(document.createElement('div'));
    setCustomCssOn(true);
    expect(sheet()?.textContent).toBe('.a { color: red; }');
    expect(document.body.lastElementChild).toBe(sheet());
    setCustomCssOn(false);
    expect(sheet()?.textContent).toBe('');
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
    expect(sheet()?.textContent).toBe('');
    expect(heard).toBe(1);
  });

  it('follows a change made in another window and caps the length', () => {
    localStorage.setItem('zenith_custom_css', '.b {}');
    localStorage.setItem('zenith_custom_css_on', '1');
    window.dispatchEvent(new StorageEvent('storage', { key: 'zenith_custom_css_on' }));
    expect(sheet()?.textContent).toBe('.b {}');
    setCustomCss('x'.repeat(CUSTOM_CSS_MAX + 10));
    expect(localStorage.getItem('zenith_custom_css')).toHaveLength(CUSTOM_CSS_MAX);
  });
});
