import { describe, expect, it } from 'vitest';
import { acceleratorFromEvent } from '../plugins/globalHotkeys';

describe('hotkey capture rejects clipboard combos', () => {
  it('blocks Ctrl+V / Ctrl+C', () => {
    expect(
      acceleratorFromEvent({
        key: 'v',
        code: 'KeyV',
        ctrlKey: true,
        altKey: false,
        shiftKey: false,
        metaKey: false,
      })
    ).toBeNull();
    expect(
      acceleratorFromEvent({
        key: 'c',
        code: 'KeyC',
        ctrlKey: true,
        altKey: false,
        shiftKey: false,
        metaKey: false,
      })
    ).toBeNull();
  });
  it('still allows Ctrl+Alt+V', () => {
    expect(
      acceleratorFromEvent({
        key: 'v',
        code: 'KeyV',
        ctrlKey: true,
        altKey: true,
        shiftKey: false,
        metaKey: false,
      })
    ).toBe('Ctrl+Alt+KeyV');
  });
});
