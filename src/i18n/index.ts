import en from './locales/en.json';

export type Strings = typeof en;

const FILES = import.meta.glob<Partial<Strings>>(['./locales/*.json', '!./locales/en.json'], {
  import: 'default',
});

export function streamStuckMessage(
  t: Strings,
  kind: string | null | undefined,
  signedIn: boolean
): string {
  if (kind === 'network') return t.streamBlockedNetwork;
  if (kind === 'bot') return signedIn ? t.streamBlockedBotSignedIn : t.streamBlockedBot;
  if (kind === 'component') return t.streamBlockedComponent;
  if (kind === 'age') return signedIn ? t.streamAgeRestrictedSignedIn : t.streamAgeRestricted;
  if (kind === 'gone') return t.streamGone;
  if (kind === 'region') return t.streamRegion;
  if (kind === 'restricted') return t.streamRestricted;
  if (kind === 'ratelimit') return t.streamRateLimited;
  return signedIn ? t.streamUnavailableStuckSignedIn : t.streamUnavailableStuck;
}

// usunięty film, blokada regionu i zła sieć nie znikają po zalogowaniu, więc tam przycisk tylko by mylił
export function streamStuckAsksSignIn(kind: string | null | undefined, signedIn: boolean): boolean {
  return (
    !signedIn &&
    !['network', 'component', 'gone', 'region', 'restricted', 'ratelimit'].includes(kind ?? '')
  );
}

// te powody są pewne już po pierwszej porażce, a ogólne „pomijam” nie mówi, że ponowna próba nic nie da
export function isDefiniteStreamFailure(kind: string | null | undefined): boolean {
  return ['age', 'gone', 'region', 'restricted', 'ratelimit'].includes(kind ?? '');
}

// komunikaty z Rusta i API są po angielsku; znane przypadki tłumaczymy, resztę pokazujemy bez zmian
export function errorText(t: Strings, e: unknown): string {
  const raw = String((e as Error)?.message ?? e);
  const http = /\bhttp (\d{3})\b/i.exec(raw);
  if (/already downloading/i.test(raw)) return t.errAlreadyDownloading;
  if (/downloads limit/i.test(raw)) return t.errDownloadsLimit;
  if (/already offline/i.test(raw)) return t.errAlreadyOffline;
  if (/no stream|empty download/i.test(raw)) return t.errNoStream;
  if (/cancelled/i.test(raw)) return t.errCancelled;
  if (/not a zenith backup/i.test(raw)) return t.errNotBackup;
  if (/backup from a newer zenith/i.test(raw)) return t.errNewerBackup;
  if (/backup too big/i.test(raw)) return t.errBackupTooBig;
  if (/not connected/i.test(raw)) return t.errNotConnected;
  if (/port \d+.*(10048|in use|busy)/i.test(raw)) return t.errPortBusy;
  if (http) return t.errHttp.replace('{code}', () => http[1]);
  if (/timed? ?out/i.test(raw)) return t.errTimeout;
  if (/error sending request|dns|connection refused|network|offline/i.test(raw))
    return t.errNetwork;
  return raw;
}

// nazwy w swoim języku, bo ktoś, kto nie zna bieżącego, musi znaleźć własny
export const LANGUAGES = [
  { code: 'en', name: 'English', locale: 'en-GB', hl: 'en' },
  { code: 'pl', name: 'Polski', locale: 'pl-PL', hl: 'pl' },
  { code: 'de', name: 'Deutsch', locale: 'de-DE', hl: 'de' },
  { code: 'es', name: 'Español', locale: 'es-ES', hl: 'es' },
  { code: 'fr', name: 'Français', locale: 'fr-FR', hl: 'fr' },
  { code: 'pt-BR', name: 'Português (Brasil)', locale: 'pt-BR', hl: 'pt' },
  { code: 'it', name: 'Italiano', locale: 'it-IT', hl: 'it' },
] as const;
export type Language = (typeof LANGUAGES)[number]['code'];

/** Każdy język poza angielskim jest angielski, dopóki `loadLanguage` go nie wczyta. */
export const translations = Object.fromEntries(LANGUAGES.map((l) => [l.code, en])) as Record<
  Language,
  Strings
>;

export async function loadLanguage(lang: Language): Promise<void> {
  if (translations[lang] !== en) return;
  const part = await FILES[`./locales/${lang}.json`]?.().catch(() => null);
  // tłumaczenie z Weblate bywa niepełne; brakujący klucz pokazuje angielski tekst zamiast pustego miejsca
  if (part) translations[lang] = { ...en, ...part };
}

export function isLanguage(v: unknown): v is Language {
  return LANGUAGES.some((l) => l.code === v);
}

/** Pierwszy język z ustawień systemu, który znamy; portugalski z Portugalii dostaje brazylijski. */
export function systemLang(wanted: readonly string[] = navigator.languages): Language {
  const base = (code: string) => code.toLowerCase().split('-')[0];
  for (const w of wanted) {
    const hit = LANGUAGES.find((l) => base(l.code) === base(w));
    if (hit) return hit.code;
  }
  return 'en';
}

export function currentLang(): Language {
  const stored = localStorage.getItem('zenith_lang');
  return isLanguage(stored) ? stored : 'en';
}

const entry = (lang: Language) => LANGUAGES.find((l) => l.code === lang) ?? LANGUAGES[0];

export function localeOf(lang: Language): string {
  return entry(lang).locale;
}

export function acceptLanguage(lang: Language): string {
  const { hl, locale } = entry(lang);
  return hl === 'en' ? 'en-US,en;q=0.9' : `${locale},${hl};q=0.9,en-US;q=0.8,en;q=0.7`;
}

export function currentT() {
  return translations[currentLang()];
}
