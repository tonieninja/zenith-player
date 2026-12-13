import { describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

import { errorText, loadLanguage, translations } from '../i18n';
import { lastfmErrorText } from '../plugins/lastfm';
import { listenbrainzErrorText } from '../plugins/listenbrainz';
import polish from '../i18n/locales/pl.json';

const en = translations.en as unknown as Record<string, string>;
const pl = polish as Record<string, string>;

describe('translations', () => {
  it('are English until the language comes from the backend', async () => {
    invoke.mockRejectedValueOnce('offline');
    await loadLanguage('pl');
    expect(translations.pl).toBe(translations.en);
    invoke.mockResolvedValue({ settings: 'Ustawienia' });
    await loadLanguage('pl');
    expect(invoke).toHaveBeenLastCalledWith('ui_texts', { lang: 'pl' });
    expect(translations.pl.settings).toBe('Ustawienia');
    await loadLanguage('pl');
    await loadLanguage('en');
    expect(invoke).toHaveBeenCalledTimes(2);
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
    const t = polish;
    expect(errorText(t, 'not a Zenith backup')).toBe(t.errNotBackup);
    expect(errorText(t, 'backup from a newer Zenith')).toBe(t.errNewerBackup);
    expect(errorText(t, 'backup too big')).toBe(t.errBackupTooBig);
    expect(errorText(t, 'session expired')).toBe(t.sessionExpired);
  });
});

describe('listenbrainz errors', () => {
  it('explains a rejected token and rate limits', () => {
    expect(listenbrainzErrorText('listenbrainz 401: invalid token', pl)).toBe(pl.lbErrToken);
    expect(listenbrainzErrorText('listenbrainz 429: slow down', en)).toBe(en.lbErrRate);
    expect(listenbrainzErrorText('listenbrainz 500: boom', en)).toContain('boom');
  });
});
