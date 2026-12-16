import { expect, it } from 'vitest';
import { LANGUAGES, type Language } from '../i18n';
import './languages';
import {
  DEFAULT_RULE,
  genreLabels,
  GENRES,
  periodLabel,
  ruleName,
  TEMPOS,
  tempoWords,
  type SmartRule,
} from '../utils/smartRule';

it('names genres and tempos in every language', () => {
  for (const { code } of LANGUAGES) {
    expect(genreLabels(code), code).toHaveLength(GENRES.length);
    expect(tempoWords(code), code).toHaveLength(TEMPOS.length);
  }
  const rule: SmartRule = { ...DEFAULT_RULE, days: 90, bpm: [120, 150], genre: 'Rock' };
  expect(ruleName(rule, 'en')).toBe('Most played · 3 months · Fast · Rock');
  expect(ruleName({ ...DEFAULT_RULE, days: 0 }, 'pl')).toBe('Najczęściej grane');
  expect(periodLabel(365, 'pl' as Language)).toBe('1 rok');
});
