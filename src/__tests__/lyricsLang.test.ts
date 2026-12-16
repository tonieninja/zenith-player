import { expect, it } from 'vitest';
import { lyricsLang } from '../lyrics/lang';

it('tells the language of a song by its script', () => {
  expect(lyricsLang('made up words\nzmyślone słowa')).toBe('');
  expect(lyricsLang('')).toBe('');
  expect(lyricsLang('水の中\n空の上')).toBe('ja');
  expect(lyricsLang('水里面\n天空上')).toBe('zh');
  expect(lyricsLang('물속에서 oh\n하늘 위로')).toBe('ko');
  expect(lyricsLang('придуманная строка')).toBe('ru');
  expect(lyricsLang('вигадана стрічка її')).toBe('uk');
});

it('one foreign word does not change the language of the song', () => {
  expect(lyricsLang('a long made up line with one слово')).toBe('');
});
