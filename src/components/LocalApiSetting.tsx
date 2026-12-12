import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { errorText, translations, type Language } from '../i18n';
import { Toggle } from './AutostartSetting';
import { pushToast } from './Toast';

const KEY = 'zenith_local_api';
const BASE = 'http://127.0.0.1:47815';

export function mcpConfig(token: string): string {
  const server = {
    type: 'http',
    url: `${BASE}/mcp`,
    headers: { Authorization: `Bearer ${token}` },
  };
  return JSON.stringify({ mcpServers: { zenith: server } }, null, 2);
}

// serwer żyje w Ruście, więc rusza przy starcie, a nie dopiero po otwarciu ustawień
export function startLocalApiIfEnabled() {
  if (localStorage.getItem(KEY) === '1') void invoke('local_api_start').catch(() => undefined);
}

export function disableLocalApi(): Promise<unknown> {
  if (localStorage.getItem(KEY) !== '1') return Promise.resolve();
  localStorage.setItem(KEY, '0');
  return invoke('local_api_stop');
}

export function LocalApiSetting({ lang }: { lang: Language }) {
  const t = translations[lang];
  const [on, setOn] = useState(() => localStorage.getItem(KEY) === '1');
  const [token, setToken] = useState<string | null>(null);
  useEffect(() => {
    if (!on) return;
    invoke<string>('local_api_start')
      .then(setToken)
      .catch((e) => pushToast(`${t.apiError}: ${errorText(t, e)}`, 'error', 6000));
  }, [on, t]);
  const toggle = () => {
    if (on) {
      setToken(null);
      void disableLocalApi().catch((e) => pushToast(`${t.apiError}: ${errorText(t, e)}`, 'error'));
    } else localStorage.setItem(KEY, '1');
    setOn(!on);
  };
  const copy = (text: string) =>
    void navigator.clipboard
      .writeText(text)
      .then(() => pushToast(t.shareCardCopied, 'success'))
      .catch(() => undefined);
  return (
    <>
      <Toggle label={t.apiTitle} desc={t.apiDesc} on={on} onChange={toggle} />
      {on && token && (
        <div className="settings-row-item settings-toggle-row">
          <div className="settings-account-info">
            <span className="setting-label">{BASE}</span>
            <span className="plugin-desc">{t.apiHint}</span>
          </div>
          <div className="local-api-actions">
            <button
              type="button"
              className="lang-option-btn settings-action-btn"
              onClick={() => copy(mcpConfig(token))}
            >
              {t.apiCopyMcp}
            </button>
            <button
              type="button"
              className="lang-option-btn settings-action-btn"
              onClick={() => copy(token)}
            >
              {t.apiCopyToken}
            </button>
            <button
              type="button"
              className="lang-option-btn settings-action-btn"
              onClick={() =>
                void invoke<string>('local_api_widget')
                  .then(copy)
                  .catch(() => undefined)
              }
            >
              {t.apiCopyWidget}
            </button>
            <button
              type="button"
              className="lang-option-btn settings-action-btn"
              onClick={() =>
                void invoke<string>('local_api_new_token')
                  .then(setToken)
                  .catch(() => undefined)
              }
            >
              {t.apiNewToken}
            </button>
          </div>
        </div>
      )}
    </>
  );
}
