import { describe, expect, it } from 'vitest';
import { parseTranslations } from '../lyrics/extras';
import { storedFlag } from '../lyrics/flag';
import {
  parseRuby,
  romanizeArabic,
  romanizeCyrillic,
  romanizeLines,
  wantsFurigana,
} from '../lyrics/romanize';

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

describe('furigana', () => {
  const ruby = (kanji: string, kana: string) =>
    `<ruby>${kanji}<rp>(</rp><rt>${kana}</rt><rp>)</rp></ruby>`;

  it('cuts a line into pieces and keeps markup from the lyrics as text', () => {
    expect(parseRuby(`今日は<b>${ruby('晴', 'は')}れ</b>`, '今日は<b>晴れ</b>')).toEqual([
      ['今日は<b>'],
      ['晴', 'は'],
      ['れ</b>'],
    ]);
  });

  it('gives up when the pieces are not the same line or nothing has a reading', () => {
    expect(parseRuby(ruby('晴', 'は'), '雨')).toBeNull();
    expect(parseRuby('ひらがな', 'ひらがな')).toBeNull();
  });

  it('is offered for japanese with kanji, not for chinese', () => {
    expect(wantsFurigana('私は本')).toBe(true);
    expect(wantsFurigana('我爱你')).toBe(false);
    expect(wantsFurigana('ひらがな')).toBe(false);
  });
});

describe('lyrics romanization', () => {
  it('romanizes korean, chinese and cyrillic lines and skips latin ones', async () => {
    const out = await romanizeLines(['사랑해요', '我爱你 hello', 'Я тебя люблю', 'just english']);
    expect(out[0]).toBe('saranghaeyo');
    expect(out[1]).toBe('wǒ ài nǐ hello');
    expect(out[2]).toBe('Ya tebya lyublyu');
    expect(out[3]).toBeUndefined();
  });

  it('romanizes arabic lines and leaves the latin part alone', async () => {
    const out = await romanizeLines(['مرحبا يا صديقي', 'hello']);
    expect(out[0]).toBe('mrhba ya sdiqi');
    expect(out[1]).toBeUndefined();
  });

  it('reads arabic letters as long vowels without guessing short ones', () => {
    expect(romanizeArabic('أنا هنا')).toBe('ana hna');
    expect(romanizeArabic('حبيبي')).toBe('hbibi');
    expect(romanizeArabic('بيت جاي')).toBe('bit jay');
    expect(romanizeArabic('على')).toBe("'la");
    expect(romanizeArabic('سؤال؟')).toBe("s'al?");
    expect(romanizeArabic('إن شاء الله')).toBe("in sha' allah");
  });

  it('uses harakat, shadda, tanwin and ta marbuta when they are written', () => {
    expect(romanizeArabic('مُحَمَّد')).toBe('muhammad');
    expect(romanizeArabic('كِتَابٌ')).toBe('kitabun');
    expect(romanizeArabic('نُور بَيْت')).toBe('nur bayt');
    expect(romanizeArabic('مَدْرَسَةٌ')).toBe('madrasatun');
    expect(romanizeArabic('سَأَلَ')).toBe("sa'ala");
    expect(romanizeArabic('شكرًا شكراً')).toBe('shkran shkran');
  });

  it('writes the article as al- and assimilates only before a marked sun letter', () => {
    expect(romanizeArabic('الْقَمَر')).toBe('al-qamar');
    expect(romanizeArabic('الشَّمْس')).toBe('ash-shams');
    expect(romanizeArabic('الشمس')).toBe('al-shms');
    expect(romanizeArabic('الآن')).toBe('al-an');
    expect(romanizeArabic('الف')).toBe('alf');
  });

  it('handles lam-alif ligatures, arabic-indic digits and persian letters', () => {
    expect(romanizeArabic('ﻻ ١٢٣ ۴۵۶')).toBe('la 123 456');
    expect(romanizeArabic('پدر چای ژاله گل کیک')).toBe('pdr chay zhalh gl kik');
  });

  it('keeps case and drops soft signs in cyrillic', () => {
    expect(romanizeCyrillic('Щастя, Київ')).toBe('Shchastya, Kiyiv');
    expect(romanizeCyrillic('Мальчик')).toBe('Malchik');
  });
});

describe('lyrics translation', () => {
  it('reads translations with and without detected language', () => {
    expect(parseTranslations([['kocham cię', 'ko'], 'witam'], 2)).toEqual([
      ['kocham cię', 'ko'],
      ['witam', null],
    ]);
    expect(parseTranslations([['a', 'en']], 2)).toBeNull();
  });
});
