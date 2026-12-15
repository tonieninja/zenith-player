const KANA = /[぀-ヿㇰ-ㇿｦ-ﾟ]/;
const HAN = /[㐀-䶿一-鿿豈-﫿]/;

export const wantsFurigana = (text: string) => KANA.test(text) && HAN.test(text);

export type Ruby = [text: string, reading: string | null][];
