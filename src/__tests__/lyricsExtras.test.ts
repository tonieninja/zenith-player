import { describe, expect, it } from 'vitest';
import { storedFlag } from '../lyrics/flag';
import { wantsFurigana } from '../lyrics/romanize';

describe('stored flag', () => {
  it('follows a changing fallback until something is saved', () => {
    localStorage.removeItem('zenith_test_flag');
    let sys = true;
    const flag = storedFlag('zenith_test_flag', () => sys);
    expect(flag.get()).toBe(true);
    sys = false;
    expect(flag.get()).toBe(false);
    flag.set(true);
    expect(flag.get()).toBe(true);
    localStorage.removeItem('zenith_test_flag');
  });
});

it('offers furigana for japanese with kanji, not for chinese', () => {
  expect(wantsFurigana('私は本')).toBe(true);
  expect(wantsFurigana('我爱你')).toBe(false);
  expect(wantsFurigana('ひらがな')).toBe(false);
});
