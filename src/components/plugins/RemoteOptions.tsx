import { useEffect, useState } from 'react';
import { errorText, translations, type Language } from '../../i18n';
import {
  allowThroughFirewall,
  forgetRemoteDevices,
  getFirewallStatus,
  getRemoteInfo,
  getRemotePairMode,
  getRemotePin,
  getRemotePort,
  restartRemote,
  setRemotePairMode,
  setRemotePin,
  setRemotePort,
  type FirewallStatus,
  type RemoteInfo,
} from '../../plugins/remoteControl';
import { RelayRemoteSetting } from '../RelaySettings';
import { OptionRow, Switch } from '../ui/OptionRow';

export function RemoteOptions({ lang, on }: { lang: Language; on: boolean }) {
  const t = translations[lang];
  const [info, setInfo] = useState<RemoteInfo | null>(null);
  const [fw, setFw] = useState<FirewallStatus | null>(null);
  const [fwBusy, setFwBusy] = useState(false);
  const [fwFailed, setFwFailed] = useState(false);
  const [port, setPort] = useState(() => String(getRemotePort()));
  const [pin, setPin] = useState(getRemotePin);
  const [pair, setPair] = useState(getRemotePairMode);
  const [error, setError] = useState('');

  useEffect(() => {
    if (!on) {
      setInfo(null);
      return;
    }
    const tick = () => void getRemoteInfo().then(setInfo);
    void getFirewallStatus().then(setFw);
    const first = window.setTimeout(tick, 300);
    const iv = window.setInterval(tick, 3000);
    return () => {
      window.clearTimeout(first);
      window.clearInterval(iv);
    };
  }, [on]);

  const restart = () => {
    if (!on) return;
    setError('');
    restartRemote()
      .then((i) => i && setInfo(i))
      .catch((e) => setError(`${t.remoteError}: ${errorText(t, e)}`));
  };
  const apply = () => {
    const n = Number(port);
    if (!Number.isInteger(n) || n < 1024 || n > 65535) {
      setPort(String(getRemotePort()));
      return;
    }
    const changed = n !== getRemotePort() || pin.trim() !== getRemotePin();
    setRemotePort(n);
    setRemotePin(pin);
    if (changed) restart();
  };
  const onEnter = (e: React.KeyboardEvent) => {
    if (e.key === 'Enter') apply();
  };
  // bez PIN-u serwer i tak wpuszcza tylko sparowane telefony, więc link QR zostaje włączony
  const pairOn = pair || !pin.trim();

  return (
    <>
      <OptionRow label={t.remoteUrl} desc={t.remoteUrlDesc}>
        {on && info?.url ? (
          <span className="remote-url">
            {info.url}
            {info.mdnsUrl && <span className="plugin-desc">{info.mdnsUrl}</span>}
          </span>
        ) : (
          on && <span className="plugin-desc">{t.remoteStarting}</span>
        )}
      </OptionRow>
      {on && fw?.windows && !fw.ruleOk && (
        <div className="remote-fw-warn" role="alert" data-testid="remote-fw-warn">
          <span>
            {fwFailed
              ? t.remoteFwFailed
              : fw.publicNetwork
                ? t.remoteFwPublic
                : fw.blocked
                  ? t.remoteFwBlocked
                  : t.remoteFwMissing}
          </span>
          <button
            type="button"
            className="np-cancel-btn"
            disabled={fwBusy}
            onClick={async () => {
              setFwBusy(true);
              const ok = await allowThroughFirewall(fw.publicNetwork);
              setFwBusy(false);
              setFwFailed(!ok);
              const next = await getFirewallStatus();
              setFw(next && !ok ? { ...next, ruleOk: false } : next);
            }}
          >
            {fwBusy ? t.remoteFwBusy : t.remoteFwFix}
          </button>
        </div>
      )}
      {on && fw?.openPort && !info?.clients && (
        <div className="remote-fw-warn" data-testid="remote-open-port">
          <span>{t.remoteLinuxFw}</span>
          <pre className="plugin-desc linux-rules">{fw.openPort}</pre>
        </div>
      )}
      {on && info?.qrSvg && (
        <div
          className="remote-qr"
          data-testid="remote-qr"
          role="img"
          aria-label={t.remoteQrAlt}
          dangerouslySetInnerHTML={{ __html: info.qrSvg }}
        />
      )}
      <OptionRow label={t.remotePairMode} desc={t.remotePairModeDesc}>
        <Switch
          on={pairOn}
          label={t.remotePairMode}
          disabled={!pin.trim()}
          onChange={() => {
            setPair(!pair);
            setRemotePairMode(!pair);
            restart();
          }}
        />
      </OptionRow>
      <OptionRow label={t.remotePort} desc={t.remotePortDesc}>
        <input
          className="settings-text-input is-short"
          type="number"
          min={1024}
          max={65535}
          aria-label={t.remotePort}
          value={port}
          onChange={(e) => setPort(e.target.value)}
          onBlur={apply}
          onKeyDown={onEnter}
        />
      </OptionRow>
      <OptionRow label={t.remotePin} desc={t.remotePinDesc}>
        <input
          className="settings-text-input is-short"
          inputMode="numeric"
          maxLength={32}
          aria-label={t.remotePin}
          value={pin}
          onChange={(e) => setPin(e.target.value)}
          onBlur={apply}
          onKeyDown={onEnter}
          spellCheck={false}
          autoComplete="off"
        />
      </OptionRow>
      {on && info && (
        <OptionRow
          label={`${t.remoteClients}: ${info.clients}`}
          desc={`${t.remotePaired}: ${info.pairedDevices}`}
        >
          {info.pairedDevices > 0 && (
            <button
              type="button"
              className="np-cancel-btn"
              onClick={() => void forgetRemoteDevices().then((i) => i && setInfo(i))}
            >
              {t.remoteForget}
            </button>
          )}
        </OptionRow>
      )}
      {error && <p className="plugin-desc">{error}</p>}
      <p className="plugin-desc">{t.remoteFirewall}</p>
      {on && <RelayRemoteSetting lang={lang} />}
    </>
  );
}
