const letters = (text: string, script: RegExp) => text.match(script)?.length ?? 0;

/** Język całej piosenki po piśmie, dla czytnika i kroju znaków; '' gdy łaciński, bo tego z liter nie widać. */
export function lyricsLang(text: string): string {
  const kana = letters(text, /[\p{sc=Hiragana}\p{sc=Katakana}]/gu);
  const han = letters(text, /\p{sc=Han}/gu);
  const counts: [string, number][] = [
    ['', letters(text, /\p{sc=Latin}/gu)],
    ['ja', kana && kana + han],
    ['zh', han],
    ['ko', letters(text, /\p{sc=Hangul}/gu)],
    [/[іїєґ]/iu.test(text) ? 'uk' : 'ru', letters(text, /\p{sc=Cyrillic}/gu)],
    ['el', letters(text, /\p{sc=Greek}/gu)],
    ['he', letters(text, /\p{sc=Hebrew}/gu)],
    ['ar', letters(text, /\p{sc=Arabic}/gu)],
    ['hi', letters(text, /\p{sc=Devanagari}/gu)],
    ['th', letters(text, /\p{sc=Thai}/gu)],
  ];
  return counts.reduce((best, next) => (next[1] > best[1] ? next : best))[0];
}
