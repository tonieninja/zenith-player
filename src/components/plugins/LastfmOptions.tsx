import { useEffect, useState } from 'react';
import { openUrl } from '@tauri-apps/plugin-opener';
import type { Strings } from '../../i18n';
import {
  lastfmBeginAuth,
  lastfmErrorText,
  lastfmFinishAuth,
  lastfmLogout,
  lastfmSetKeys,
  lastfmSetService,
  lastfmStatus,
  type LastfmStatus,
} from '../../plugins/lastfm';
import { lastfmLove, scrobbleMainArtist } from '../../plugins/scrobbleData';
import { ExternalLink } from '../ui/ExternalLink';
import { FlagRow } from '../ui/FlagRow';
import { OptionRow } from '../ui/OptionRow';
import { Select } from '../ui/Select';
import { OtherPlayers } from './OtherPlayers';

const SERVICE_NAME: Record<LastfmStatus['service'], string> = {
  lastfm: 'Last.fm',
  librefm: 'Libre.fm',
};

export function LastfmOptions({ t }: { t: Strings }) {
  const [st, setSt] = useState<LastfmStatus | null>(null);
  const [key, setKey] = useState('');
  const [secret, setSecret] = useState('');
  const [error, setError] = useState('');
  useEffect(() => {
    lastfmStatus().then(setSt, () => undefined);
  }, []);
  const run = (p: Promise<LastfmStatus>) =>
    void p
      .then((next) => {
        setSt(next);
        setError('');
      })
      .catch((e) => setError(lastfmErrorText(String(e), t)));
  const service = st?.service ?? 'lastfm';
  const err = error && <p className="plugin-desc">{error}</p>;

  if (st?.user)
    return (
      <>
        <OptionRow
          label={
            t.lastfmConnectedAs.replace('{user}', () => st.user ?? '') +
            (service === 'librefm' ? ' · Libre.fm' : '')
          }
        >
          <button type="button" className="np-cancel-btn" onClick={() => run(lastfmLogout())}>
            {t.lastfmDisconnect}
          </button>
        </OptionRow>
        <FlagRow flag={scrobbleMainArtist} label={t.scrobbleMain} desc={t.scrobbleMainDesc} />
        <FlagRow flag={lastfmLove} label={t.lastfmLove} desc={t.lastfmLoveDesc} />
        <OtherPlayers t={t} />
        {err}
      </>
    );
  return (
    <>
      <OptionRow label={t.lfmService}>
        <Select<LastfmStatus['service']>
          value={service}
          ariaLabel={t.lfmService}
          options={(['lastfm', 'librefm'] as const).map((value) => ({
            value,
            label: SERVICE_NAME[value],
          }))}
          onChange={(v) => {
            if (v !== service) run(lastfmSetService(v));
          }}
        />
      </OptionRow>
      {!st?.configured ? (
        <>
          <p className="plugin-desc">
            {t.lastfmKeysHint}{' '}
            <ExternalLink href="https://www.last.fm/api/account/create">
              last.fm/api/account/create
            </ExternalLink>
          </p>
          <OptionRow label={t.lfmApiKey}>
            <input
              className="settings-text-input"
              value={key}
              aria-label={t.lfmApiKey}
              onChange={(e) => setKey(e.target.value)}
              spellCheck={false}
            />
          </OptionRow>
          <OptionRow label={t.lfmSecret}>
            <input
              className="settings-text-input"
              type="password"
              value={secret}
              aria-label={t.lfmSecret}
              onChange={(e) => setSecret(e.target.value)}
              spellCheck={false}
            />
          </OptionRow>
          <div className="option-actions">
            <button
              type="button"
              className="np-cancel-btn"
              onClick={() => run(lastfmSetKeys(key, secret))}
            >
              {t.lastfmSave}
            </button>
          </div>
        </>
      ) : (
        <OptionRow
          label={(st.pending ? t.lastfmFinishHint : t.lastfmConnectHint).replace(
            '{service}',
            () => SERVICE_NAME[service]
          )}
        >
          <button
            type="button"
            className="np-cancel-btn"
            onClick={() =>
              run(
                st.pending
                  ? lastfmFinishAuth()
                  : lastfmBeginAuth().then((url) => openUrl(url).then(lastfmStatus, lastfmStatus))
              )
            }
          >
            {st.pending ? t.lastfmFinish : t.lastfmConnect}
          </button>
        </OptionRow>
      )}
      {err}
    </>
  );
}
