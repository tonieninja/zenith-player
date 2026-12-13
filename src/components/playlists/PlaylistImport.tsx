import { useEffect, useState } from 'react';
import {
  isTrackListText,
  parseTrackList,
  readPlaylistLink,
  SERVICE_NAMES,
} from '../../api/linkImport';
import { createWithTracks } from '../../api/playlistManager';
import {
  canReadSpotifyPlaylists,
  type ImportResult,
  isSpotifyConnected,
  listSpotifyPlaylists,
  matchOnYoutube,
  type SpotifyPlaylist,
  spotifyPlaylistTracks,
  type SpotifyTrack,
} from '../../api/spotify';
import { searchSongsStrict } from '../../api/youtube';
import { errorText, type Language, translations } from '../../i18n';
import { Select } from '../ui/Select';
import { fill } from './format';
import { SpotifyConnect, useSpotifyDialog } from './SpotifyDialogs';
import './PlaylistManager.css';

export function PlaylistImport({
  lang,
  initialLink,
  onClose,
  onImported,
}: {
  lang: Language;
  initialLink?: string;
  onClose: () => void;
  onImported: (name: string) => void;
}) {
  const t = translations[lang];
  const [connected, setConnected] = useState(
    () => isSpotifyConnected() && canReadSpotifyPlaylists()
  );
  const [lists, setLists] = useState<SpotifyPlaylist[] | null>(null);
  const [pick, setPick] = useState('');
  const [link, setLink] = useState(initialLink ?? '');
  const [phase, setPhase] = useState<'idle' | 'reading' | 'matching' | 'done'>('idle');
  const busy = phase === 'reading' || phase === 'matching';
  const dialogRef = useSpotifyDialog(busy ? undefined : onClose);
  const [progress, setProgress] = useState({ done: 0, total: 0 });
  const [result, setResult] = useState<(ImportResult & { total: number; note?: string }) | null>(
    null
  );
  const [error, setError] = useState<string | null>(null);
  const failText = t.pmImportFailed;

  useEffect(() => {
    if (!connected) return;
    listSpotifyPlaylists().then(
      (l) => {
        setLists(l);
        setPick(l[0]?.id ?? '');
      },
      (e) => {
        setError(fill(failText, { err: errorText(t, e) }));
        if (String((e as Error).message).includes('not connected')) setConnected(false);
      }
    );
  }, [connected, failText, t]);

  const run = async (name: string, desc: string, tracks: SpotifyTrack[], note?: string) => {
    setProgress({ done: 0, total: tracks.length });
    setPhase('matching');
    const r = await matchOnYoutube(
      tracks,
      (q) => searchSongsStrict(q, lang),
      (done, total) => setProgress({ done, total })
    );
    const title = name.slice(0, 150);
    if (r.videoIds.length) {
      await createWithTracks(title, desc, 'PRIVATE', r.videoIds, lang);
      onImported(title);
    }
    setResult({ ...r, total: tracks.length, note });
    setPhase('done');
  };

  const guard = async (job: () => Promise<void>) => {
    setError(null);
    try {
      await job();
    } catch (e) {
      const known: Record<string, string> = {
        unsupported: t.pmImportUnsupported,
        amazon: t.pmImportAmazon,
        not_found: t.pmImportNotFound,
        empty: t.pmImportEmpty,
      };
      setError(known[String(e)] ?? fill(failText, { err: errorText(t, e) }));
      setPhase('idle');
    }
  };

  const fromLink = () =>
    guard(async () => {
      const text = link.trim();
      if (isTrackListText(text)) {
        const tracks = parseTrackList(text);
        if (!tracks.length) return setError(t.pmImportEmpty);
        return run(t.pmImportListName, t.pmImportListDesc, tracks);
      }
      setPhase('reading');
      const l = await readPlaylistLink(text);
      const service = SERVICE_NAMES[l.service];
      const note = !l.partial
        ? undefined
        : l.service === 'spotify'
          ? t.pmImportPartialSpotify
          : fill(t.pmImportPartial, { got: l.tracks.length, total: l.total ?? '?', service });
      await run(l.name || service, fill(t.pmImportedFrom, { service }), l.tracks, note);
    });

  const fromAccount = () =>
    guard(async () => {
      const pl = lists?.find((p) => p.id === pick);
      if (!pl) return;
      setPhase('reading');
      const tracks = await spotifyPlaylistTracks(pl.id);
      await run(pl.name || 'Spotify', t.pmSpotifyImportedDesc, tracks);
    });

  return (
    <div className="pm-dialog-backdrop" onClick={busy ? undefined : onClose}>
      <div
        ref={dialogRef}
        tabIndex={-1}
        className="pm-dialog pm-spotify"
        role="dialog"
        aria-label={t.pmImportTitle}
        onClick={(e) => e.stopPropagation()}
      >
        <h3>{t.pmImportTitle}</h3>
        {phase === 'done' && result ? (
          <>
            <p>
              {fill(t.pmSpotifyImportDone, {
                matched: result.videoIds.length,
                total: result.total,
              })}
            </p>
            {result.note && <p className="pm-hint">{result.note}</p>}
            {result.unmatched.length > 0 && (
              <div className="pm-unmatched">
                <span>{t.pmSpotifyNotOnYtm}</span>
                <ul>
                  {result.unmatched.map((e, i) => (
                    <li key={`${e.title}-${i}`}>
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
            </div>
          </>
        ) : (
          <>
            <label className="pm-field">
              <span>{t.pmImportLink}</span>
              <textarea
                rows={3}
                value={link}
                disabled={busy}
                spellCheck={false}
                placeholder="https://open.spotify.com/playlist/..."
                onChange={(e) => setLink(e.target.value)}
              />
            </label>
            <p className="pm-hint">{t.pmImportLinkHint}</p>
            {busy && (
              <div className="pm-progress">
                <div style={{ width: `${(progress.done / Math.max(1, progress.total)) * 100}%` }} />
                <span>
                  {phase === 'reading' ? t.pmImportReading : fill(t.pmSpotifyFinding, progress)}
                </span>
              </div>
            )}
            <div className="pm-dialog-actions">
              <button className="pm-btn" disabled={busy} onClick={onClose}>
                {t.pmCancel}
              </button>
              <button
                className="pm-btn pm-btn-accent"
                disabled={!link.trim() || busy}
                onClick={() => void fromLink()}
              >
                {t.pmSpotifyImportGo}
              </button>
            </div>
            <details className="pm-import-account">
              <summary>{t.pmImportFromSpotify}</summary>
              {!connected ? (
                <>
                  <p className="pm-hint">{t.pmSpotifyReadHint}</p>
                  <SpotifyConnect
                    lang={lang}
                    failText={failText}
                    onClose={onClose}
                    onConnected={() => setConnected(true)}
                  />
                </>
              ) : lists === null ? (
                <p className="pm-hint">{t.pmSpotifyLoading}</p>
              ) : lists.length === 0 ? (
                <p className="pm-hint">{t.pmSpotifyNoPlaylists}</p>
              ) : (
                <>
                  <label className="pm-field">
                    <span>{t.pmSpotifyPick}</span>
                    <Select<string>
                      value={pick}
                      onChange={setPick}
                      ariaLabel={t.pmSpotifyPick}
                      options={lists.map((p) => ({ value: p.id, label: `${p.name} (${p.total})` }))}
                    />
                  </label>
                  <div className="pm-dialog-actions">
                    <button
                      className="pm-btn pm-btn-accent"
                      disabled={!pick || busy}
                      onClick={() => void fromAccount()}
                    >
                      {t.pmSpotifyImportGo}
                    </button>
                  </div>
                </>
              )}
            </details>
          </>
        )}
        {error && <p className="pm-error">{error}</p>}
      </div>
    </div>
  );
}
