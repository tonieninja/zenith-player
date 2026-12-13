import { openUrl } from '@tauri-apps/plugin-opener';
import { useEffect, useRef, useState } from 'react';
import type { PlaylistEntry } from '../../api/playlistManager';
import {
  connectSpotify,
  disconnectSpotify,
  type ExportResult,
  exportToSpotify,
  getSpotifyClientId,
  isSpotifyConnected,
  setSpotifyClientId,
  SPOTIFY_REDIRECT_URI,
  spotifyTokenUnreadable,
} from '../../api/spotify';
import { useLatest } from '../../hooks/useLatest';
import { errorText, type Language, translations } from '../../i18n';
import { fill } from './format';

// fokus na okienko i Escape jak klik w tło; w trakcie dopasowywania close jest puste, więc nic się nie dzieje
export function useSpotifyDialog(close: (() => void) | undefined) {
  const ref = useRef<HTMLDivElement | null>(null);
  const closeRef = useLatest(close);
  useEffect(() => ref.current?.focus(), []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented || !closeRef.current) return;
      e.preventDefault();
      closeRef.current();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [closeRef]);
  return ref;
}

export function SpotifyExport({
  lang,
  name,
  description,
  entries,
  onClose,
}: {
  lang: Language;
  name: string;
  description: string;
  entries: PlaylistEntry[];
  onClose: () => void;
}) {
  const t = translations[lang];
  const [connected, setConnected] = useState(isSpotifyConnected());
  const [phase, setPhase] = useState<'idle' | 'matching' | 'done'>('idle');
  const dialogRef = useSpotifyDialog(phase === 'matching' ? undefined : onClose);
  const [progress, setProgress] = useState({ done: 0, total: entries.length });
  const [result, setResult] = useState<ExportResult | null>(null);
  const [error, setError] = useState<string | null>(null);

  const start = async () => {
    setError(null);
    setPhase('matching');
    try {
      const r = await exportToSpotify(name, description, entries, (done, total) =>
        setProgress({ done, total })
      );
      setResult(r);
      setPhase('done');
    } catch (e) {
      setError(fill(t.pmSpotifyFailed, { err: errorText(t, e) }));
      setPhase('idle');
      if (String((e as Error).message).includes('not connected')) setConnected(false);
    }
  };

  return (
    <div className="pm-dialog-backdrop" onClick={phase === 'matching' ? undefined : onClose}>
      <div
        ref={dialogRef}
        tabIndex={-1}
        className="pm-dialog pm-spotify"
        role="dialog"
        aria-label={t.pmSpotify}
        onClick={(e) => e.stopPropagation()}
      >
        <h3>{t.pmSpotify}</h3>
        {!connected ? (
          <SpotifyConnect
            lang={lang}
            failText={t.pmSpotifyFailed}
            onClose={onClose}
            onConnected={() => setConnected(true)}
          />
        ) : phase === 'done' && result ? (
          <>
            <p>{fill(t.pmSpotifyDone, { matched: result.matched, total: entries.length })}</p>
            {result.unmatched.length > 0 && (
              <div className="pm-unmatched">
                <span>{t.pmSpotifyUnmatched}</span>
                <ul>
                  {result.unmatched.map((e, i) => (
                    <li key={`${e.videoId}-${i}`}>
                      {e.title} <em>{e.artist}</em>
                    </li>
                  ))}
                </ul>
              </div>
            )}
            <div className="pm-dialog-actions">
              <button className="pm-btn" onClick={onClose}>
                {t.pmCancel}
              </button>
              <button
                className="pm-btn pm-btn-accent"
                onClick={() => void openUrl(result.playlistUrl)}
              >
                {t.pmSpotifyOpen}
              </button>
            </div>
          </>
        ) : (
          <>
            <p className="pm-hint">{t.pmSpotifyConnected}</p>
            {phase === 'matching' && (
              <div className="pm-progress">
                <div style={{ width: `${(progress.done / Math.max(1, progress.total)) * 100}%` }} />
                <span>{fill(t.pmSpotifyMatching, progress)}</span>
              </div>
            )}
            <div className="pm-dialog-actions">
              <button
                className="pm-btn"
                disabled={phase === 'matching'}
                onClick={() => {
                  disconnectSpotify();
                  setConnected(false);
                }}
              >
                {t.pmSpotifyDisconnect}
              </button>
              <button
                className="pm-btn pm-btn-accent"
                disabled={phase === 'matching'}
                onClick={() => void start()}
              >
                {t.pmSpotify}
              </button>
            </div>
          </>
        )}
        {error && <p className="pm-error">{error}</p>}
      </div>
    </div>
  );
}

export function SpotifyConnect({
  lang,
  failText,
  onClose,
  onConnected,
}: {
  lang: Language;
  failText: string;
  onClose: () => void;
  onConnected: () => void;
}) {
  const t = translations[lang];
  const [clientId, setClientId] = useState(getSpotifyClientId());
  const [waiting, setWaiting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [unreadable] = useState(spotifyTokenUnreadable);

  const connect = async () => {
    setError(null);
    setSpotifyClientId(clientId);
    setWaiting(true);
    try {
      await connectSpotify();
      onConnected();
    } catch (e) {
      setError(fill(failText, { err: errorText(t, e) }));
    } finally {
      setWaiting(false);
    }
  };

  return (
    <>
      <label className="pm-field">
        <span>{t.pmSpotifyClientId}</span>
        <input value={clientId} onChange={(e) => setClientId(e.target.value)} spellCheck={false} />
      </label>
      <p className="pm-hint">{fill(t.pmSpotifyClientHelp, { uri: SPOTIFY_REDIRECT_URI })}</p>
      {unreadable && !error && (
        <p className="pm-error">{fill(t.pmSpotifyUnreadable, { err: unreadable })}</p>
      )}
      <div className="pm-dialog-actions">
        <button className="pm-btn" onClick={onClose}>
          {t.pmCancel}
        </button>
        <button
          className="pm-btn pm-btn-accent"
          disabled={!clientId.trim() || waiting}
          onClick={() => void connect()}
        >
          {waiting ? t.pmSpotifyWaiting : t.pmSpotifyConnect}
        </button>
      </div>
      {error && <p className="pm-error">{error}</p>}
    </>
  );
}
