import { useEffect, useState, type FormEvent } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { translations, type Language, type Strings } from '../i18n';
import { isMac } from '../utils/auxWindow';

type Note = 'proxyChecking' | 'proxyOn' | 'proxyOff' | 'proxyRestart';

const failure = (t: Strings, e: unknown) =>
  ({
    address: t.proxyBadAddress,
    login: t.proxyBadLogin,
    connect: t.proxyNoConnection,
    unreadable: t.proxyUnreadable,
  })[String(e)] ?? String(e);

/** Wyłącza proxy; połączenia idą wprost od razu, bez restartu. */
export const turnOffProxy = () => invoke('proxy_set', { address: '' });

export function ProxySetting({ lang }: { lang: Language }) {
  const t = translations[lang];
  const [saved, setSaved] = useState('');
  const [address, setAddress] = useState('');
  const [note, setNote] = useState<Note | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    invoke<string>('proxy_get').then(
      (a) => {
        setSaved(a);
        setAddress(a);
      },
      (e: unknown) => String(e) === 'unreadable' && setError(t.proxyUnreadable)
    );
  }, [t]);
  const save = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setNote(address.trim() ? 'proxyChecking' : null);
    try {
      const got = await invoke<{ address: string; restart: boolean }>('proxy_set', { address });
      setSaved(got.address);
      setAddress(got.address);
      setNote(got.restart ? 'proxyRestart' : got.address ? 'proxyOn' : 'proxyOff');
    } catch (err) {
      setNote(null);
      setError(failure(t, err));
    }
  };
  const busy = note === 'proxyChecking';
  return (
    <form className="settings-row-item settings-toggle-row" onSubmit={(e) => void save(e)}>
      <div className="settings-account-info">
        <span className="setting-label">{t.proxyTitle}</span>
        <span className="plugin-desc">{t.proxyDesc}</span>
        {isMac() && <span className="plugin-desc">{t.proxyMac}</span>}
      </div>
      <div className="proxy-setting-field">
        <input
          className="settings-text-input"
          value={address}
          placeholder="socks5://127.0.0.1:1080"
          aria-label={t.proxyTitle}
          autoComplete="off"
          spellCheck={false}
          onChange={(e) => {
            setAddress(e.target.value);
            setNote(null);
            setError(null);
          }}
        />
        <button
          type="submit"
          className="np-cancel-btn"
          disabled={busy || (address.trim() === saved && !error)}
        >
          {t.proxySave}
        </button>
        {note === 'proxyRestart' && (
          <button
            type="button"
            className="np-cancel-btn"
            onClick={() => void invoke('app_restart').catch((e) => setError(String(e)))}
          >
            {t.updateRestart}
          </button>
        )}
      </div>
      <span className="plugin-desc proxy-setting-status" role="status">
        {error ?? (note && t[note])}
      </span>
    </form>
  );
}
