import { useState } from 'react';
import {
  relayGroupCode,
  relayGroupJoin,
  relayGroupLeave,
  relayGroupReset,
  relayRemoteReset,
  relayRemoteSet,
  relaySetServer,
  useRelayStatus,
  type RelayStatus,
} from '../api/relay';
import { errorText, translations, type Language } from '../i18n';
import { pushToast } from './Toast';

/** Pilot przez internet: przełącznik i kod QR w ustawieniach wtyczki pilota. */
export function RelayRemoteSetting({ lang }: { lang: Language }) {
  const t = translations[lang];
  const [st, setSt] = useRelayStatus();
  if (!st) return null;
  const run = (p: Promise<RelayStatus>) =>
    void p.then(setSt).catch((e) => pushToast(errorText(t, e), 'error'));
  return (
    <>
      <div className="plugin-setting-row">
        <div className="plugin-setting-label">
          <span>{t.relayRemote}</span>
          <span className="plugin-desc">{t.relayRemoteDesc}</span>
        </div>
        <button
          role="switch"
          aria-checked={st.remoteOn}
          aria-label={t.relayRemote}
          type="button"
          className={`plugin-toggle ${st.remoteOn ? 'on' : ''}`}
          onClick={() => run(relayRemoteSet(!st.remoteOn))}
        >
          <span className="plugin-toggle-knob" />
        </button>
      </div>
      {st.remoteOn && st.remoteQr && (
        <>
          <div
            className="remote-qr"
            data-testid="relay-qr"
            role="img"
            aria-label={t.relayQrAlt}
            dangerouslySetInnerHTML={{ __html: st.remoteQr }}
          />
          <div className="plugin-setting-row">
            <span className="plugin-desc">{st.server}</span>
            <button type="button" className="np-cancel-btn" onClick={() => run(relayRemoteReset())}>
              {t.relayRemoteReset}
            </button>
          </div>
        </>
      )}
    </>
  );
}

/** „Graj wszędzie”: kod łączenia komputerów, lista połączonych i serwer pośredniczący. */
export function HandoffSetting({ lang }: { lang: Language }) {
  const t = translations[lang];
  const [st, setSt] = useRelayStatus();
  const [code, setCode] = useState('');
  const [server, setServer] = useState<string | null>(null);
  if (!st) return null;
  const fail = (e: unknown) => pushToast(errorText(t, e), 'error');
  const copy = (code: Promise<string>, peers = st.peers) =>
    void code
      .then(async (c) => {
        setSt({ ...st, groupOn: true, peers });
        await navigator.clipboard.writeText(c);
        pushToast(t.shareCardCopied, 'success');
      })
      .catch(fail);
  const join = () => {
    const c = code.trim();
    if (!c) return;
    void relayGroupJoin(c)
      .then((s) => {
        setSt(s);
        setCode('');
      })
      .catch(() => pushToast(t.handoffBadCode, 'error'));
  };
  const saveServer = () => {
    if (server === null || server.trim() === st.server) return;
    void relaySetServer(server)
      .then((s) => {
        setSt(s);
        setServer(null);
      })
      .catch(() => pushToast(t.relayServerBad, 'error'));
  };
  return (
    <div className="settings-row-item local-files-row" data-testid="handoff-setting">
      <span className="setting-label">{t.handoffTitle}</span>
      <span className="plugin-desc">{t.handoffDesc}</span>
      <div className="local-api-actions relay-actions">
        <button
          type="button"
          className="lang-option-btn settings-action-btn"
          onClick={() => copy(relayGroupCode())}
        >
          {t.handoffCopy}
        </button>
      </div>
      <div className="local-api-actions relay-actions">
        <input
          className="settings-text-input relay-input"
          aria-label={t.handoffJoin}
          placeholder={t.handoffJoin}
          value={code}
          onChange={(e) => setCode(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && join()}
          spellCheck={false}
          autoComplete="off"
        />
        <button type="button" className="lang-option-btn settings-action-btn" onClick={join}>
          {t.handoffJoinBtn}
        </button>
      </div>
      {st.groupOn && (
        <>
          <span className="setting-label">{t.handoffLinked}</span>
          {st.groupServer && (
            <span className="plugin-desc">
              {t.relayServer}: {st.groupServer}
            </span>
          )}
          {st.peers.length ? (
            st.peers.map((p) => (
              <div key={p.id} className="local-files-folder">
                <span title={p.name}>{p.name}</span>
              </div>
            ))
          ) : (
            <span className="plugin-desc">{t.handoffNone}</span>
          )}
          <div className="local-api-actions">
            <button
              type="button"
              className="np-cancel-btn"
              onClick={() => void relayGroupLeave().then(setSt).catch(fail)}
            >
              {t.handoffLeave}
            </button>
            <button
              type="button"
              className="np-cancel-btn"
              onClick={() => copy(relayGroupReset(), [])}
            >
              {t.handoffNewCode}
            </button>
          </div>
          <span className="plugin-desc">{t.handoffNewCodeDesc}</span>
        </>
      )}
      <span className="setting-label">{t.relayServer}</span>
      <span className="plugin-desc">{t.relayServerDesc}</span>
      <input
        className="settings-text-input relay-input"
        aria-label={t.relayServer}
        value={server ?? st.server}
        onChange={(e) => setServer(e.target.value)}
        onBlur={saveServer}
        onKeyDown={(e) => e.key === 'Enter' && saveServer()}
        spellCheck={false}
        autoComplete="off"
      />
    </div>
  );
}
