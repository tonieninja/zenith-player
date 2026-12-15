import { describe, expect, it } from 'vitest';
import { errorText, loadLanguage, translations } from '../i18n';
import { lastfmErrorText } from '../plugins/lastfm';
import { listenbrainzErrorText } from '../plugins/listenbrainz';

await loadLanguage('pl');
const en = translations.en as unknown as Record<string, string>;
const pl = translations.pl as unknown as Record<string, string>;

describe('translations', () => {
  it('are English until the language is loaded', async () => {
    expect(translations.it).toBe(translations.en);
    await loadLanguage('it');
    expect(translations.it.settings).toBe('Impostazioni');
    expect(Object.keys(translations.it)).toEqual(Object.keys(en));
  });

  it('every key has a non-empty text in both languages', () => {
    for (const k of Object.keys(en)) {
      expect(en[k]?.trim(), `en.${k}`).toBeTruthy();
      expect(pl[k]?.trim(), `pl.${k}`).toBeTruthy();
    }
  });
});

describe('last.fm errors', () => {
  it('maps known codes and messages to sentences, keeps unknown raw text', () => {
    expect(lastfmErrorText('last.fm 14: Unauthorized Token', en)).toBe(en.lfmErrNotApproved);
    expect(lastfmErrorText('last.fm 10: Invalid API key', pl)).toBe(pl.lfmErrKey);
    expect(lastfmErrorText('API key and shared secret are 32 hex characters each', en)).toBe(
      en.lfmErrFormat
    );
    expect(lastfmErrorText('error sending request for url', en)).toBe(en.lfmErrNetwork);
    expect(lastfmErrorText('last.fm 99: weird', en)).toContain('weird');
  });
});

describe('backend errors', () => {
  it('translates the Rust backup messages', () => {
    const t = translations.pl;
    expect(errorText(t, 'not a Zenith backup')).toBe(t.errNotBackup);
    expect(errorText(t, 'backup from a newer Zenith')).toBe(t.errNewerBackup);
    expect(errorText(t, 'backup too big')).toBe(t.errBackupTooBig);
  });
});

describe('listenbrainz errors', () => {
  it('explains a rejected token and rate limits', () => {
    expect(listenbrainzErrorText('listenbrainz 401: invalid token', pl)).toBe(pl.lbErrToken);
    expect(listenbrainzErrorText('listenbrainz 429: slow down', en)).toBe(en.lbErrRate);
    expect(listenbrainzErrorText('listenbrainz 500: boom', en)).toContain('boom');
  });
});
