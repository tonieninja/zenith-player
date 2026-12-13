import { useState, useSyncExternalStore } from 'react';
import {
  Bookmark,
  BookmarkCheck,
  Download,
  Link,
  ListPlus,
  Loader2,
  MoreHorizontal,
  UserCheck,
  UserPlus,
} from 'lucide-react';
import {
  inLibrary,
  isEditablePlaylist,
  loadPlaylistItems,
  subscribeSaved,
  type OpenedCollection,
  type Track,
} from '../../api/youtube';
import { exportPlaylist, type PlaylistFile } from '../../api/playlistManager';
import { currentLang, errorText, translations } from '../../i18n';
import { copyLink } from '../../plugins/copyTrackLink';
import {
  downloadAll,
  DOWNLOADS_ID,
  getBulk,
  stopBulk,
  subscribeBulk,
} from '../../plugins/offlineDownloads';
import { pluginManager } from '../../plugins';
import { isYouTubeVideoId } from '../../utils/covers';
import { isPinned, playlistShelf } from '../../utils/playlists';
import { withCollectionMeta } from '../../utils/tracks';
import { pinAndTell } from '../SidebarPlaylists';
import { pushToast } from '../Toast';
import { PopoverMenu, type PopoverItem } from '../ui/PopoverMenu';

type T = (typeof translations)['en'];
export type OnSave = (id: string, on: boolean) => Promise<void>;

/** Zapis w bibliotece albo, dla id kanału, subskrypcja wykonawcy. */
export function LibraryButton({
  id,
  saved,
  onSave,
  t,
}: {
  id: string;
  saved: boolean;
  onSave: OnSave;
  t: Record<string, string>;
}) {
  const on = useSyncExternalStore(subscribeSaved, () => inLibrary(id, saved));
  const [busy, setBusy] = useState(false);
  const artist = id.startsWith('UC');
  const Icon = artist ? (on ? UserCheck : UserPlus) : on ? BookmarkCheck : Bookmark;
  const add = artist ? t.subscribe : t.saveToLibrary;
  return (
    <button
      type="button"
      className={'primary-action-btn artist-action-btn' + (on ? ' is-saved' : '')}
      title={on ? (artist ? t.unsubscribe : t.removeFromLibrary) : undefined}
      aria-busy={busy}
      onClick={() => {
        // drugie kliknięcie w trakcie wysłałoby zapis i cofnięcie naraz
        if (busy) return;
        setBusy(true);
        void onSave(id, !on).finally(() => setBusy(false));
      }}
    >
      <Icon size={18} /> {on ? (artist ? t.subscribed : t.inLibrary) : add}
    </button>
  );
}

export function CopyLinkButton({ url, t }: { url: string; t: Record<string, string> }) {
  return (
    <button
      type="button"
      className="primary-action-btn artist-action-btn is-icon"
      aria-label={t.ctxCopyLink}
      title={t.ctxCopyLink}
      onClick={() => void copyAndTell(url)}
    >
      <Link size={18} />
    </button>
  );
}

async function copyAndTell(url: string) {
  const ok = await copyLink(url);
  const t = translations[currentLang()];
  pushToast(ok ? t.linkCopied : t.linkCopyFailed, ok ? 'success' : 'error');
}

async function downloadAndTell(listId: string, tracks: Track[]) {
  // pobranie to wybór użytkownika; wyłączona wtyczka ukrywałaby tylko listę pobranych
  pluginManager.setEnabled('offline-downloads', true);
  const res = await downloadAll(listId, tracks);
  if (!res) return;
  const t = translations[currentLang()];
  if (!res.saved && !res.failed) return pushToast(t.dlAllNothing, 'info');
  const saved = t.dlAllSaved.replace('{n}', String(res.saved));
  if (!res.failed) return pushToast(saved, 'success');
  pushToast(
    `${saved} ${t.dlAllFailed
      .replace('{n}', String(res.failed))
      .replace('{err}', () => errorText(t, res.error))}`,
    'error',
    8000
  );
}

/** Przyciski obok „Odtwórz wszystko” na stronie albumu, playlisty i ulubionych. */
export function CollectionActions({
  collection,
  items,
  keep,
  onSave,
  onQueue,
  onRadio,
  extra,
  t,
}: {
  collection: OpenedCollection;
  items: Track[];
  keep: (track: Track) => boolean;
  onSave: OnSave;
  onQueue: (tracks: Track[], title: string) => void;
  onRadio: (collection: OpenedCollection) => void;
  /** Czynności tylko tej listy, np. zmiana nazwy kolekcji. */
  extra?: PopoverItem[];
  t: T;
}) {
  const [busy, setBusy] = useState(false);
  const bulk = useSyncExternalStore(subscribeBulk, getBulk);
  const shelf = playlistShelf.useValue();
  const { playlistId, saved, title } = collection;
  const editable = !!playlistId && isEditablePlaylist(playlistId);

  // strona rośnie w trakcie wczytywania, a kolejka, pobranie i plik mają mieć całą listę
  const withAll = async (run: (tracks: Track[]) => void | Promise<void>) => {
    if (busy) return;
    setBusy(true);
    try {
      let tracks = items;
      // miks przy każdym pytaniu jest inny, więc zostaje to, co widać
      if (editable) {
        const res = await loadPlaylistItems(collection.id, currentLang());
        if (!res.items.length || res.cut) throw new Error(t.listIncomplete);
        tracks = withCollectionMeta(collection, res.items, t.variousArtists);
      }
      await run(tracks);
    } catch (e) {
      pushToast(errorText(t, e), 'error');
    } finally {
      setBusy(false);
    }
  };

  const exportAs = (ext: PlaylistFile) => () =>
    void withAll(async (tracks) => {
      const entries = tracks.map((x) => ({
        videoId: x.id,
        title: x.title,
        artist: x.artist,
        album: x.album ?? '',
        durationSec: x.durationSec ?? null,
      }));
      const path = await exportPlaylist(ext, title, entries);
      pushToast(
        t.pmExportSaved.replace('{path}', () => path),
        'success',
        6000
      );
    });

  const menu: PopoverItem[] = [
    { key: 'csv', section: t.pmExport, label: t.pmExportCsv, onSelect: exportAs('csv') },
    { key: 'json', section: t.pmExport, label: t.pmExportJson, onSelect: exportAs('json') },
    { key: 'm3u', section: t.pmExport, label: t.pmExportM3u, onSelect: exportAs('m3u') },
  ];
  if (playlistId) {
    const url = `https://music.youtube.com/playlist?list=${encodeURIComponent(playlistId)}`;
    menu.unshift({ key: 'link', label: t.ctxCopyLink, onSelect: () => void copyAndTell(url) });
  }
  // podcast też ma listę PL…, ale radio z odcinków to przypadkowa muzyka
  if (/^(PL|OLAK5uy|RDCLAK)/.test(playlistId ?? '') && !collection.id.startsWith('MPSP'))
    menu.unshift({ key: 'radio', label: t.artistRadio, onSelect: () => onRadio(collection) });

  if (extra) menu.unshift(...extra);
  if (/^(VL|PL|OLAK5uy|RDCLAK|MPREb|MPSP|lib:|mix:)/.test(collection.id))
    menu.unshift({
      key: 'pin',
      label: isPinned(shelf, collection.id) ? t.unpin : t.pin,
      onSelect: () => pinAndTell(collection, t),
    });

  const canDownload = collection.id !== DOWNLOADS_ID && items.some((x) => isYouTubeVideoId(x.id));
  const downloading = bulk?.lists.includes(collection.id) ? bulk : null;
  const dlLabel = downloading ? t.dlAllStop : t.dlAll;
  return (
    <>
      {playlistId && saved !== undefined && (
        <LibraryButton key={playlistId} id={playlistId} saved={saved} onSave={onSave} t={t} />
      )}
      <button
        type="button"
        className="primary-action-btn artist-action-btn is-icon"
        aria-label={t.ctxAddToQueue}
        title={t.ctxAddToQueue}
        aria-busy={busy}
        disabled={!items.length}
        onClick={() => void withAll((tracks) => onQueue(tracks.filter(keep), title))}
      >
        <ListPlus size={18} />
      </button>
      {canDownload && (
        <button
          type="button"
          className={'primary-action-btn artist-action-btn' + (downloading ? '' : ' is-icon')}
          aria-label={dlLabel}
          title={dlLabel}
          aria-busy={busy}
          onClick={() => {
            if (downloading) stopBulk();
            else void withAll((tracks) => void downloadAndTell(collection.id, tracks.filter(keep)));
          }}
        >
          {downloading ? (
            <>
              <Loader2 size={18} className="spin-icon" /> {downloading.done + 1}/{downloading.total}
            </>
          ) : (
            <Download size={18} />
          )}
        </button>
      )}
      <PopoverMenu
        align="left"
        ariaLabel={t.more}
        triggerClassName="primary-action-btn artist-action-btn is-icon"
        trigger={<MoreHorizontal size={18} />}
        items={menu}
      />
    </>
  );
}
