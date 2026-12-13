const KANA = /[぀-ヿㇰ-ㇿｦ-ﾟ]/;
const HAN = /[㐀-䶿一-鿿豈-﫿]/;

/** Kana nad kanji ma sens tylko w japońskim tekście, a samo kanji bez kany to zwykle chiński. */
export const wantsFurigana = (text: string) => KANA.test(text) && HAN.test(text);

/** Linia w kawałkach; czytanie mają tylko kawałki z kanji. */
export type Ruby = [text: string, reading: string | null][];
