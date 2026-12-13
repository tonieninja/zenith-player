import { useEffect, useState, type ReactNode } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { FolderOpen, History, Link2, Music } from 'lucide-react';
import {
  isTrackListText,
  parseTrackList,
  readPlaylistLink,
  SERVICE_NAMES,
} from '../../api/linkImport';
import {
  canReadSpotifyLibrary,
  listSpotifyPlaylists,
  spotifyLikedTracks,
  spotifyPlaylistTracks,
  type SpotifyTrack,
} from '../../api/spotify';
import {
  loadTransfer,
  startTransfer,
  useTransfer,
  watchTransfer,
  type SourceList,
} from '../../api/transfer';
import { errorText, type Language, translations } from '../../i18n';
import { TitledDialog } from '../dialogs/TitledDialog';
import { LocalFilesSetting } from '../LocalFilesSetting';
import { TakeoutImport } from '../settings/TakeoutImport';
import { ExternalLink } from '../ui/ExternalLink';
import { fill } from './format';
import { SpotifyConnect } from './SpotifyDialogs';
import { TransferView } from './TransferView';
import './PlaylistManager.css';

type Step = 'start' | 'spotify' | 'link' | 'history' | 'files' | 'pick';

/** Lista do wyboru; z konta Spotify utwory pobierają się dopiero po zaznaczeniu. */
interface Offer {
  name: string;
  liked: boolean;
  total: number | null;
  load: () => Promise<SpotifyTrack[]>;
}

/** Przenoszenie muzyki z innych serwisów, z historii YouTube Music i z dysku. */
export function MoveMusic({
  lang,
  link: firstLink = '',
  onClose,
}: {
  lang: Language;
  link?: string;
  onClose: () => void;
}) {
  const t = translations[lang];
  const { job } = useTransfer();
  const [step, setStep] = useState<Step>(firstLink ? 'link' : 'start');
  const [link, setLink] = useState(firstLink);
  const [offers, setOffers] = useState<Offer[]>([]);
  const [off, setOff] = useState(new Set<number>());
  const [connected, setConnected] = useState(canReadSpotifyLibrary);
  const [reading, setReading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(watchTransfer, []);
  useEffect(() => void loadTransfer(), []);

  const go = (next: Step) => {
    setError(null);
    setStep(next);
  };

  const guard = async (work: () => Promise<void>) => {
    setError(null);
    setReading(true);
    try {
      await work();
    } catch (e) {
      const known: Record<string, string> = {
        unsupported: t.pmImportUnsupported,
        amazon: t.pmImportAmazon,
        not_found: t.pmImportNotFound,
        empty: t.pmImportEmpty,
      };
      setError(known[String(e)] ?? fill(t.pmImportFailed, { err: errorText(t, e) }));
      if (String((e as Error).message).includes('not connected')) setConnected(false);
    } finally {
      setReading(false);
    }
  };

  const offer = (list: Offer[]) => {
    setOffers(list);
    setOff(new Set());
    setStep('pick');
  };

  const fromFile = () =>
    guard(async () => {
      const lists = await invoke<SourceList[] | null>('spotify_file_lists');
      if (!lists) return;
      if (!lists.length) return setError(t.moveFileEmpty);
      offer(
        lists.map((l) => ({
          name: l.liked ? t.moveLiked : l.name,
          liked: !!l.liked,
          total: l.tracks.length,
          load: async () => l.tracks,
        }))
      );
    });

  const fromAccount = () =>
    guard(async () => {
      const lists = await listSpotifyPlaylists();
      offer([
        { name: t.moveLiked, liked: true, total: null, load: spotifyLikedTracks },
        ...lists.map((p) => ({
          name: p.name,
          liked: false,
          total: p.total,
          load: () => spotifyPlaylistTracks(p.id),
        })),
      ]);
    });

  const fromLink = () =>
    guard(async () => {
      const text = link.trim();
      if (isTrackListText(text)) {
        const tracks = parseTrackList(text);
        if (!tracks.length) return setError(t.pmImportEmpty);
        void startTransfer([{ name: t.pmImportListName, tracks }], t.pmImportListDesc);
        return;
      }
      const l = await readPlaylistLink(text);
      const service = SERVICE_NAMES[l.service];
      const note = !l.partial
        ? undefined
        : l.service === 'spotify'
          ? t.pmImportPartialSpotify
          : fill(t.pmImportPartial, { got: l.tracks.length, total: l.total ?? '?', service });
      const about = fill(t.pmImportedFrom, { service });
      void startTransfer([{ name: l.name || service, tracks: l.tracks }], about, note);
    });

  const fromPicked = () =>
    guard(async () => {
      const lists: SourceList[] = [];
      for (const o of offers.filter((_, i) => !off.has(i)))
        lists.push({ name: o.name || 'Spotify', liked: o.liked, tracks: await o.load() });
      if (!lists.some((l) => l.tracks.length)) return setError(t.pmImportEmpty);
      void startTransfer(lists, t.pmSpotifyImportedDesc);
    });

  const toggle = (i: number) =>
    setOff((prev) => {
      const next = new Set(prev);
      if (!next.delete(i)) next.add(i);
      return next;
    });

  const source = (icon: ReactNode, title: string, desc: string, run: () => void) => (
    <button type="button" className="move-source" onClick={run}>
      {icon}
      <span>
        <strong>{title}</strong>
        <small>{desc}</small>
      </span>
    </button>
  );
  const actions = (main?: ReactNode, to: Step = 'start') => (
    <div className="pm-dialog-actions">
      <button type="button" className="pm-btn" disabled={reading} onClick={() => go(to)}>
        {t.back}
      </button>
      {main}
    </div>
  );
  const chosen = offers.filter((_, i) => !off.has(i));
  const total = chosen.reduce((n, o) => n + (o.total ?? 0), 0);

  return (
    <TitledDialog title={t.moveTitle} onClose={onClose} t={t}>
      <div className="move" aria-busy={reading}>
        {job ? (
          <TransferView t={t} job={job} onClose={onClose} />
        ) : step === 'start' ? (
          <>
            <p className="pm-hint">{t.moveDesc}</p>
            {source(<Music size={20} />, 'Spotify', t.moveSpotifyDesc, () => go('spotify'))}
            {source(<Link2 size={20} />, 'Apple Music, Deezer, TIDAL', t.moveLinkDesc, () =>
              go('link')
            )}
            {source(<History size={20} />, 'YouTube Music', t.moveHistoryDesc, () => go('history'))}
            {source(<FolderOpen size={20} />, t.localTitle, t.moveFilesDesc, () => go('files'))}
          </>
        ) : step === 'spotify' ? (
          <>
            <h3>{t.moveFileTitle}</h3>
            <p className="pm-hint">
              {t.moveFileHint}{' '}
              <ExternalLink href="https://www.spotify.com/account/privacy/">
                {t.movePrivacyPage}
              </ExternalLink>
            </p>
            <div>
              <button
                type="button"
                className="pm-btn pm-btn-accent"
                disabled={reading}
                onClick={() => void fromFile()}
              >
                {t.historyImportPick}
              </button>
            </div>
            <h3>{t.moveLinkTitle}</h3>
            <p className="pm-hint">{t.moveSpotifyLinkHint}</p>
            <div>
              <button type="button" className="pm-btn" onClick={() => go('link')}>
                {t.moveLinkPaste}
              </button>
            </div>
            <details className="pm-import-account" open={connected}>
              <summary>{t.pmImportFromSpotify}</summary>
              {connected ? (
                <button
                  type="button"
                  className="pm-btn"
                  disabled={reading}
                  onClick={() => void fromAccount()}
                >
                  {reading ? t.pmSpotifyLoading : t.moveShowLibrary}
                </button>
              ) : (
                <>
                  <p className="pm-hint">{t.pmSpotifyReadHint}</p>
                  <SpotifyConnect
                    lang={lang}
                    failText={t.pmImportFailed}
                    onConnected={() => setConnected(true)}
                  />
                </>
              )}
            </details>
            {actions()}
          </>
        ) : step === 'link' ? (
          <>
            <label className="pm-field">
              <span>{t.pmImportLink}</span>
              <textarea
                rows={4}
                value={link}
                disabled={reading}
                spellCheck={false}
                placeholder="https://open.spotify.com/playlist/..."
                onChange={(e) => setLink(e.target.value)}
              />
            </label>
            <p className="pm-hint">{t.pmImportLinkHint}</p>
            {actions(
              <button
                type="button"
                className="pm-btn pm-btn-accent"
                disabled={!link.trim() || reading}
                onClick={() => void fromLink()}
              >
                {reading ? t.pmImportReading : t.moveStart}
              </button>
            )}
          </>
        ) : step === 'pick' ? (
          <>
            <h3>{t.movePickTitle}</h3>
            <ul className="move-picks">
              {offers.map((o, i) => (
                <li key={i}>
                  <label>
                    <input
                      type="checkbox"
                      checked={!off.has(i)}
                      disabled={reading}
                      onChange={() => toggle(i)}
                    />
                    <span>{o.name || 'Spotify'}</span>
                    {o.total !== null && <small>{o.total}</small>}
                  </label>
                </li>
              ))}
            </ul>
            {/* jedno wyszukanie z przerwą trwa niecałą sekundę */}
            <p className="pm-hint">{fill(t.moveTime, { min: Math.ceil((total * 0.8) / 60) })}</p>
            {actions(
              <button
                type="button"
                className="pm-btn pm-btn-accent"
                disabled={!chosen.length || reading}
                onClick={() => void fromPicked()}
              >
                {reading ? t.pmSpotifyLoading : t.moveStart}
              </button>,
              'spotify'
            )}
          </>
        ) : (
          <>
            {step === 'history' ? (
              <TakeoutImport t={t} lang={lang} />
            ) : (
              <LocalFilesSetting lang={lang} />
            )}
            {actions()}
          </>
        )}
        {error && (
          <p className="pm-error" role="alert">
            {error}
          </p>
        )}
      </div>
    </TitledDialog>
  );
}
