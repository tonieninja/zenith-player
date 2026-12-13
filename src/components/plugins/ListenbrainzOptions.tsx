import { useEffect, useState } from 'react';
import type { Strings } from '../../i18n';
import {
  listenbrainzErrorText,
  listenbrainzLogout,
  listenbrainzSetToken,
  listenbrainzStatus,
  type ListenbrainzStatus,
} from '../../plugins/listenbrainz';
import { scrobbleMainArtist } from '../../plugins/scrobbleData';
import { ExternalLink } from '../ui/ExternalLink';
import { FlagRow } from '../ui/FlagRow';
import { OptionRow } from '../ui/OptionRow';
import { OtherPlayers } from './OtherPlayers';

export function ListenbrainzOptions({ t }: { t: Strings }) {
  const [st, setSt] = useState<ListenbrainzStatus | null>(null);
  const [token, setToken] = useState('');
  const [api, setApi] = useState('');
  const [error, setError] = useState('');
  useEffect(() => {
    listenbrainzStatus().then(setSt, () => undefined);
  }, []);
  const run = (p: Promise<ListenbrainzStatus>) =>
    void p
      .then((next) => {
        setSt(next);
        setError('');
        setToken('');
      })
      .catch((e) => setError(listenbrainzErrorText(String(e), t)));
  const err = error && <p className="plugin-desc">{error}</p>;

  // pusta nazwa to serwer bez kont (Maloja, Koito), też połączony
  if (st?.user != null)
    return (
      <>
        <OptionRow
          label={
            st.user
              ? t.lbConnectedAs.replace('{user}', () => st.user ?? '')
              : t.lbConnectedTo.replace('{server}', () => st.server ?? '')
          }
          desc={st.user && st.server}
        >
          <button type="button" className="np-cancel-btn" onClick={() => run(listenbrainzLogout())}>
            {t.lastfmDisconnect}
          </button>
        </OptionRow>
        <FlagRow flag={scrobbleMainArtist} label={t.scrobbleMain} desc={t.scrobbleMainDesc} />
        <OtherPlayers t={t} />
        {err}
      </>
    );
  return (
    <>
      <p className="plugin-desc">
        {t.lbTokenHint}{' '}
        <ExternalLink href="https://listenbrainz.org/settings/">
          listenbrainz.org/settings
        </ExternalLink>
      </p>
      <OptionRow label={t.lbToken}>
        <input
          className="settings-text-input"
          type="password"
          value={token}
          aria-label={t.lbToken}
          onChange={(e) => setToken(e.target.value)}
          spellCheck={false}
        />
      </OptionRow>
      <OptionRow label={t.lbServer} desc={t.lbServerHint}>
        <input
          className="settings-text-input"
          value={api}
          placeholder="https://api.listenbrainz.org/1"
          aria-label={t.lbServer}
          onChange={(e) => setApi(e.target.value)}
          spellCheck={false}
        />
      </OptionRow>
      <div className="option-actions">
        <button
          type="button"
          className="np-cancel-btn"
          disabled={!token.trim()}
          onClick={() => run(listenbrainzSetToken(token, api))}
        >
          {t.lastfmSave}
        </button>
      </div>
      {err}
    </>
  );
}
