import { translations, type Language } from '../i18n';

type Strings = (typeof translations)['en'];

type Rule = {
  re: RegExp;
  text: (t: Strings, m: RegExpMatchArray) => string;
};

const fill = (s: string, vars: Record<string, string>) =>
  s.replace(/\{(\w+)\}/g, (all, k: string) => vars[k] ?? all);

const httpText = (t: Strings, code: string) =>
  code === '404'
    ? t.lyrReasonHttp404
    : code === '429'
      ? t.lyrReasonHttp429
      : Number(code) >= 500
        ? fill(t.lyrReasonHttp5xx, { code })
        : fill(t.lyrReasonHttp, { code });

const RULES: Rule[] = [
  { re: /Musixmatch request timed out/i, text: (t) => t.lyrReasonMxmTimeout },
  { re: /timed out after (\d+)\s*s/i, text: (t, m) => fill(t.lyrReasonTimeout, { n: m[1] }) },
  { re: /^All lyrics sources are turned off$/i, text: (t) => t.lyrReasonAllOff },
  { re: /^No lyrics found for this track$/i, text: (t) => t.lyrReasonNotFound },
  { re: /no Lyrics tab on YouTube Music/i, text: (t) => t.lyrReasonNoYtmTab },
  { re: /Lyrics tab exists but returned no text/i, text: (t) => t.lyrReasonYtmEmpty },
  { re: /Not in the Lyrics\.ovh database/i, text: (t) => t.lyrReasonOvhMissing },
  { re: /Empty response from/i, text: (t) => t.lyrReasonEmptyResponse },
  { re: /No matching track in the Musixmatch catalog/i, text: (t) => t.lyrReasonMxmNoTrack },
  { re: /Musixmatch returned no lyrics body/i, text: (t) => t.lyrReasonMxmNoBody },
  {
    re: /\(captcha\)|cooling down after a captcha|token request is cooling down/i,
    text: (t) => t.lyrReasonMxmCaptcha,
  },
  { re: /decoy track|restricted token/i, text: (t) => t.lyrReasonMxmToken },
  { re: /Failed to get Musixmatch token|token\.get failed/i, text: (t) => t.lyrReasonMxmTokenFail },
  { re: /Musixmatch marks this track as instrumental/i, text: (t) => t.lyrReasonMxmInstrumental },
  { re: /signature is unavailable|signature secret not found/i, text: (t) => t.lyrReasonMxmSecret },
  { re: /Community API unavailable/i, text: (t) => t.lyrReasonCommunityDown },
  {
    re: /API status (\d+)/i,
    text: (t, m) =>
      m[1] === '404' ? t.lyrReasonApi404 : fill(t.lyrReasonApiStatus, { code: m[1] }),
  },
  {
    re: /Genius (search was )?blocked|denied automated access/i,
    text: (t) => t.lyrReasonGeniusBlocked,
  },
  { re: /No search result on Genius/i, text: (t) => t.lyrReasonGeniusNoResult },
  {
    re: /No usable Genius result|did not return a close enough/i,
    text: (t) => t.lyrReasonGeniusNoMatch,
  },
  { re: /Genius marks this track as instrumental/i, text: (t) => t.lyrReasonGeniusInstrumental },
  { re: /Genius marks this track as unreleased/i, text: (t) => t.lyrReasonGeniusUnreleased },
  { re: /lyrics could not be extracted/i, text: (t) => t.lyrReasonExtractFailed },
  { re: /not signed in/i, text: (t) => t.lyrReasonNeedsSignIn },
  {
    re: /Failed to fetch|NetworkError|Load failed|network|error sending request|dns|connection/i,
    text: (t) => t.lyrReasonNetwork,
  },
  { re: /HTTP\s*(\d{3})/i, text: (t, m) => httpText(t, m[1]) },
];

function translateOne(raw: string, lang: Language): string {
  const text = raw.trim();
  for (const rule of RULES) {
    const m = text.match(rule.re);
    if (m) return rule.text(translations[lang], m);
  }
  return text;
}

export function localizeLyricsReason(reason: string, lang: Language): string {
  if (!reason) return '';
  const parts = reason.match(/^(?:app|desktop) API:\s*(.*?);\s*(?:web|community) API:\s*(.*)$/i);
  if (parts) {
    const a = translateOne(parts[1], lang);
    const b = translateOne(parts[2], lang);
    if (a === b) return a;
    return fill(translations[lang].lyrReasonBoth, { a, b });
  }
  return translateOne(reason, lang);
}
