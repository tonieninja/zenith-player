// słownik kuromoji ma 17 MB, więc idzie z CDN przy pierwszej japońskiej piosence zamiast do instalatora
const JA_DICT = 'https://cdn.jsdelivr.net/npm/@sglkc/kuromoji@1.1.0/dict/';

const KANA = /[぀-ヿㇰ-ㇿｦ-ﾟ]/;
const HAN = /[㐀-䶿一-鿿豈-﫿]/;
const HAN_RUN = /[㐀-䶿一-鿿豈-﫿]+/g;
const HANGUL = /[ᄀ-ᇿ㄰-㆏가-힯]/;
const CYRILLIC = /[Ѐ-ӿ]/;

const CYR: Record<string, string> = {
  а: 'a',
  б: 'b',
  в: 'v',
  г: 'g',
  ґ: 'g',
  д: 'd',
  ђ: 'đ',
  е: 'e',
  ё: 'yo',
  є: 'ye',
  ж: 'zh',
  з: 'z',
  и: 'i',
  і: 'i',
  ї: 'yi',
  й: 'y',
  ј: 'j',
  к: 'k',
  л: 'l',
  љ: 'lj',
  м: 'm',
  н: 'n',
  њ: 'nj',
  о: 'o',
  п: 'p',
  р: 'r',
  с: 's',
  т: 't',
  ћ: 'ć',
  у: 'u',
  ў: 'w',
  ф: 'f',
  х: 'kh',
  ц: 'ts',
  ч: 'ch',
  џ: 'dž',
  ш: 'sh',
  щ: 'shch',
  ъ: '',
  ы: 'y',
  ь: '',
  э: 'e',
  ю: 'yu',
  я: 'ya',
};

export function romanizeCyrillic(text: string): string {
  return [...text]
    .map((ch) => {
      const low = ch.toLowerCase();
      const out = CYR[low];
      if (out === undefined) return ch;
      return ch === low || !out ? out : out[0].toUpperCase() + out.slice(1);
    })
    .join('');
}

const ARABIC = /[\u0620-\u064A\u066E-\u06D3\u06FA-\u06FF\uFB50-\uFDFF\uFE70-\uFEFC]/;

const AR: Record<string, string> = {
  ء: "'",
  ؤ: "'",
  ئ: "'",
  ب: 'b',
  ت: 't',
  ث: 'th',
  ج: 'j',
  ح: 'h',
  خ: 'kh',
  د: 'd',
  ذ: 'dh',
  ر: 'r',
  ز: 'z',
  س: 's',
  ش: 'sh',
  ص: 's',
  ض: 'd',
  ط: 't',
  ظ: 'z',
  ع: "'",
  غ: 'gh',
  ف: 'f',
  ق: 'q',
  ك: 'k',
  ل: 'l',
  م: 'm',
  ن: 'n',
  ه: 'h',
  پ: 'p',
  چ: 'ch',
  ژ: 'zh',
  گ: 'g',
  ک: 'k',
  ڤ: 'v',
  ٹ: 't',
  ڈ: 'd',
  ڑ: 'r',
  ں: 'n',
  ہ: 'h',
  ھ: 'h',
};
const AR_VOWEL_LETTERS = 'اآأإٱوىيیےةۃ';
const AR_SUN = 'تثدذرزسشصضطظلن';
const AR_PUNCT: Record<string, string> = {
  '،': ',',
  '؛': ';',
  '؟': '?',
  '۔': '.',
  '٪': '%',
  '٫': '.',
  '٬': ',',
};
const FATHATAN = '\u064B';
const SHADDA = '\u0651';
const SUKUN = '\u0652';
const AR_MARK = /[\u064B-\u0652\u0670]/;
// znaki koraniczne, tatwil i znaczniki kierunku nie mają wymowy, a rozbijałyby słowo
const AR_SILENT =
  /[\u0610-\u061A\u0653-\u065F\u06D6-\u06ED\u061C\u0640\u200C-\u200F\u202A-\u202E\u2066-\u2069]/g;

function arabicVowel(marks: string): string {
  if (marks.includes(FATHATAN)) return 'an';
  if (marks.includes('\u064C')) return 'un';
  if (marks.includes('\u064D')) return 'in';
  if (marks.includes('\u064E') || marks.includes('\u0670')) return 'a';
  if (marks.includes('\u064F')) return 'u';
  if (marks.includes('\u0650')) return 'i';
  return '';
}

type ArUnit = { c: string; m: string };

function arabicWord(w: ArUnit[]): string {
  if (!w.length) return '';
  if (w.map((u) => u.c).join('') === 'الله') return 'allah';
  let out = '';
  let start = 0;
  if ((w[0].c === 'ا' || w[0].c === 'ٱ') && w[1]?.c === 'ل' && w.length >= 4) {
    const sun = w[2];
    // asymilacja al- tylko, gdy szadda na literze słonecznej mówi to wprost (ALA-LC pisze al-)
    if (AR_SUN.includes(sun.c) && sun.m.includes(SHADDA)) {
      out = `a${AR[sun.c]}-`;
      sun.m = sun.m.replace(SHADDA, '');
    } else out = 'al-';
    start = 2;
  }
  let last = '';
  for (let k = start; k < w.length; k++) {
    const { c, m } = w[k];
    const first = k === start;
    const next = w[k + 1]?.c ?? '';
    const prev = w[k - 1];
    const v = arabicVowel(m);
    const dbl = m.includes(SHADDA);
    // długa samogłoska po krótkiej tej samej nie podwaja się: kitab, nie kitaab
    const long = (x: string) => (last === x ? '' : x);
    // و i ي bez znaków to spółgłoska albo długa samogłoska; krótkich samogłosek nie zgadujemy
    const glide = (cons: string, vow: string) => {
      if (dbl || v) return cons + (dbl ? cons : '') + v;
      if (m.includes(SUKUN) || last) return last === vow ? '' : cons;
      return first || 'اآىةۃ'.includes(next || '-') || 'اآٱ'.includes(prev?.c ?? '-') ? cons : vow;
    };
    let s: string;
    if (c === 'ا' || c === 'ٱ') {
      if (prev?.m.includes(FATHATAN)) s = '';
      else if (v === 'an') s = 'an';
      else s = first ? v || 'a' : long('a');
    } else if (c === 'آ') s = first ? 'a' : "'a";
    else if (c === 'أ') s = (first ? '' : "'") + (v || (first ? 'a' : ''));
    else if (c === 'إ') s = first ? 'i' : "'i";
    else if (c === 'ى') s = v === 'an' ? 'an' : last === 'i' ? '' : long('a');
    else if (c === 'ة' || c === 'ۃ') s = long('a') + (v ? `t${v}` : '');
    else if (c === 'و') s = glide('w', 'u');
    else if (c === 'ي' || c === 'ی') s = glide('y', 'i');
    else if (c === 'ے') s = 'e';
    else s = AR[c] + (dbl ? AR[c] : '') + v;
    out += s;
    last = v.length === 1 ? v : '';
  }
  return out;
}

/** Uproszczona ALA-LC bez znaków diakrytycznych; bez harakatów wynik jest przybliżony. */
export function romanizeArabic(text: string): string {
  let out = '';
  let word: ArUnit[] = [];
  for (const ch of text.normalize('NFKC').replace(AR_SILENT, '')) {
    if (AR_MARK.test(ch)) {
      if (word.length) word[word.length - 1].m += ch;
      continue;
    }
    if (AR[ch] !== undefined || AR_VOWEL_LETTERS.includes(ch)) {
      word.push({ c: ch, m: '' });
      continue;
    }
    out += arabicWord(word);
    word = [];
    const code = ch.charCodeAt(0);
    if (code >= 0x0660 && code <= 0x0669) out += code - 0x0660;
    else if (code >= 0x06f0 && code <= 0x06f9) out += code - 0x06f0;
    else out += AR_PUNCT[ch] ?? ch;
  }
  return out + arabicWord(word);
}

type Converter = { convert(text: string, opts: Record<string, string>): Promise<string> };
let kuroshiro: Promise<Converter> | null = null;

function japanese(): Promise<Converter> {
  kuroshiro ??= (async () => {
    const [{ default: Kuroshiro }, { default: Analyzer }] = await Promise.all([
      import('@sglkc/kuroshiro'),
      import('@sglkc/kuroshiro-analyzer-kuromoji'),
    ]);
    const k = new Kuroshiro();
    await k.init(new Analyzer({ dictPath: JA_DICT }));
    return k as Converter;
  })().catch((e) => {
    // bez tego jedna nieudana próba (offline) blokowałaby japoński do restartu
    kuroshiro = null;
    throw e;
  });
  return kuroshiro;
}

const tidy = (s: string) =>
  s
    .replace(/\s+/g, ' ')
    .replace(/\s([,.!?」』)])/g, '$1')
    .trim();

/** Linia alfabetem łacińskim albo undefined, gdy nie ma czego romanizować. */
export async function romanizeLines(lines: string[]): Promise<(string | undefined)[]> {
  // kanji bez kany w japońskiej piosence to nadal japoński, nie chiński
  const ja = lines.some((l) => KANA.test(l));
  const needJa = ja && lines.some((l) => KANA.test(l) || HAN.test(l));
  const kuro = needJa ? await japanese() : null;
  const needKo = lines.some((l) => HANGUL.test(l));
  const needZh = !ja && lines.some((l) => HAN.test(l));
  const [ko, zh] = await Promise.all([
    needKo ? import('es-hangul') : null,
    needZh ? import('pinyin-pro') : null,
  ]);

  const out: (string | undefined)[] = [];
  for (const [i, line] of lines.entries()) {
    let r: string | undefined;
    if (kuro && (KANA.test(line) || HAN.test(line))) {
      r = await kuro.convert(line, { to: 'romaji', mode: 'spaced', romajiSystem: 'hepburn' });
    } else if (ko && HANGUL.test(line)) {
      r = ko.romanize(line);
    } else if (zh && HAN.test(line)) {
      r = line.replace(HAN_RUN, (m) => ` ${zh.pinyin(m, { separator: ' ' })} `);
    } else if (CYRILLIC.test(line)) {
      r = romanizeCyrillic(line);
    } else if (ARABIC.test(line)) {
      r = romanizeArabic(line);
    }
    if (r === undefined) continue;
    const clean = tidy(r);
    if (clean && clean.toLowerCase() !== line.trim().toLowerCase()) out[i] = clean;
  }
  return out;
}

/** Kana nad kanji ma sens tylko w japońskim tekście, a samo kanji bez kany to zwykle chiński. */
export const wantsFurigana = (text: string) => KANA.test(text) && HAN.test(text);

const RUBY = /<ruby>([^<]+)<rp>\(<\/rp><rt>([^<]+)<\/rt><rp>\)<\/rp><\/ruby>/g;

export type Ruby = [text: string, reading?: string][];

/** Zapis z kuroshiro pocięty na kawałki; null, gdy po złożeniu nie wychodzi ta sama linia. */
export function parseRuby(html: string, line: string): Ruby | null {
  const out: Ruby = [];
  let at = 0;
  for (const m of html.matchAll(RUBY)) {
    if (m.index > at) out.push([html.slice(at, m.index)]);
    out.push([m[1], m[2]]);
    at = m.index + m[0].length;
  }
  if (at < html.length) out.push([html.slice(at)]);
  return out.some((r) => r[1]) && out.map((r) => r[0]).join('') === line ? out : null;
}

/** Linie z czytaniami nad kanji w zapisie `<ruby>`; bez kanji w linii zostaje dziura. */
export async function furiganaLines(lines: string[]): Promise<(string | undefined)[]> {
  const kuro = await japanese();
  const out: (string | undefined)[] = [];
  for (const [i, line] of lines.entries()) {
    if (!HAN.test(line)) continue;
    const r = await kuro.convert(line, { to: 'hiragana', mode: 'furigana' });
    if (parseRuby(r, line)) out[i] = r;
  }
  return out;
}
