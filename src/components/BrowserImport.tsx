import { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { translations, type Language, type Strings } from '../i18n';
import { ModalOverlay } from './ui/ModalOverlay';

type Profile = { browser: string; profile: string; path: string; firefox: boolean };

export function importErrorText(t: Strings, code: string, browser: string): string {
  const text =
    code === 'locked'
      ? t.biLocked
      : code === 'app_bound'
        ? t.biAppBound
        : code === 'no_google'
          ? t.biNoGoogle
          : code === 'keyring'
            ? t.biKeyring
            : t.biFailed;
  return text.replace('{browser}', () => browser);
}

export function BrowserImport({
  lang,
  className,
  onImported,
}: {
  lang: Language;
  className: string;
  onImported: () => Promise<boolean>;
}) {
  const t = translations[lang];
  const [profiles, setProfiles] = useState<Profile[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const close = () => {
    if (busy === null) setProfiles(null);
  };
  const open = async () => {
    setError(null);
    setProfiles(await invoke<Profile[]>('browser_profiles').catch(() => []));
  };
  const pick = async (p: Profile) => {
    setBusy(p.path);
    setError(null);
    try {
      const applied = await invoke<boolean>('browser_import_session', { path: p.path });
      if (applied && (await onImported())) {
        setProfiles(null);
        return;
      }
      // ciasteczka przeszły, ale Google ich nie uznał: sesja w tej przeglądarce już wygasła
      setError(t.biExpired.replace('{browser}', () => p.browser));
    } catch (e) {
      setError(importErrorText(t, String(e), p.browser));
    } finally {
      setBusy(null);
    }
  };
  return (
    <>
      <button type="button" className={className} onClick={() => void open()}>
        {t.biButton}
      </button>
      {profiles && (
        <ModalOverlay onClick={close} onEscape={close} testId="browser-import">
          <div className="glass-modal-container" onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <h2>{t.biTitle}</h2>
            </div>
            <div className="modal-body np-modal-body">
              <p className="plugin-desc">{t.biDesc}</p>
              {profiles.length === 0 ? (
                <p className="plugin-desc">{t.biNone}</p>
              ) : (
                <div className="browser-import-list">
                  {profiles.map((p) => (
                    <button
                      key={p.path}
                      type="button"
                      className="lang-option-btn settings-action-btn"
                      disabled={busy !== null}
                      onClick={() => void pick(p)}
                    >
                      {busy === p.path ? t.working : `${p.browser} · ${p.profile}`}
                    </button>
                  ))}
                </div>
              )}
              {error && (
                <p className="settings-update-status tone-error" role="alert">
                  {error}
                </p>
              )}
              <div className="np-actions">
                <button className="np-cancel-btn" disabled={busy !== null} onClick={close}>
                  {t.pmCancel}
                </button>
              </div>
            </div>
          </div>
        </ModalOverlay>
      )}
    </>
  );
}
