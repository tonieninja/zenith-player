import { useCallback, useMemo, useRef, useState } from 'react';
import {
  addToCollection,
  type Collection,
  collectionOf,
  deleteCollection,
  renameCollection,
  saveCollection,
} from '../api/library';
import { addMissingTracks, saveEpisode } from '../api/playlistManager';
import {
  addToPlaylist,
  AlreadyInPlaylistError,
  deletePlaylist,
  isEditablePlaylist,
  type LibraryCategory,
  renamePlaylist,
  toPlainPlaylistId,
  type Track,
} from '../api/youtube';
import { pushToast } from '../components/Toast';
import { errorText, type Language, type Strings, translations } from '../i18n';
import { isYouTubeVideoId } from '../utils/covers';
import { episodeStart, rememberEpisode } from '../utils/episodes';
import { lastPlaylist, rememberPlaylist } from '../utils/lastPlaylist';
import type { ListTarget } from '../utils/listActions';
import { collectionLabel, playlistShelf, tracksLabel } from '../utils/playlists';
import { isViewingPlaylist } from '../utils/tracks';
import type { Dialogs } from './useDialogs';
import type { FeedState } from './useFeedState';
import type { LibraryState } from './useLibraryState';
import type { Navigation } from './useNavigation';
import type { PlayerState } from './usePlayerState';

interface PlaylistTargetsDeps {
  feeds: FeedState;
  player: PlayerState;
  library: LibraryState;
  dialogs: Dialogs;
  nav: Navigation;
  lang: Language;
  t: Strings;
  loadUserPlaylists: () => Promise<void>;
  loadLibrary: (category?: LibraryCategory) => Promise<void>;
}

export function usePlaylistTargets({
  feeds,
  player,
  library,
  dialogs,
  nav,
  lang,
  t,
  loadUserPlaylists,
  loadLibrary,
}: PlaylistTargetsDeps) {
  const { setSections, activeMood, setActiveMood, setBrowseTitle, setBrowseEmptyKind, feedSeqRef } =
    feeds;
  const { currentTrack, setPlayingFrom, playingFromIdRef } = player;
  const { activeTab, navigateTo, openLibrary } = nav;
  const { libAuthed, userPlaylists, setUserPlaylists, setLibSections, libCategory, libView } =
    library;
  const plShelf = playlistShelf.useValue();
  const { ctxMenu, setCtxMenu, libCollections, setNewCollectionFor } = dialogs;
  const addCurrentToPlaylistRef = useRef<
    (pl: Track, allowDuplicate?: boolean, picked?: Track) => Promise<boolean>
  >(() => Promise.resolve(false));
  // true, gdy utwór jest już w playliście, także jako duplikat, który odrzucił YouTube
  const addCurrentToPlaylist = useCallback(
    async (pl: Track, allowDuplicate = false, picked?: Track) => {
      const track = picked ?? currentTrack;
      if (!track) return false;
      const L = translations[lang];
      try {
        await addToPlaylist(pl.id, track.id, lang, { allowDuplicate });
        pushToast(
          L.addedToPlaylist.replace('{name}', () => pl.title),
          'success'
        );
        return true;
      } catch (e) {
        if (e instanceof AlreadyInPlaylistError) {
          pushToast(
            L.alreadyInPlaylist.replace('{name}', () => pl.title),
            'info',
            6000,
            {
              label: L.addAnyway,
              onClick: () => void addCurrentToPlaylistRef.current(pl, true, track),
            }
          );
          return true;
        }
        pushToast(L.addToPlaylistFailed, 'error');
        return false;
      }
    },
    [currentTrack, lang]
  );
  addCurrentToPlaylistRef.current = addCurrentToPlaylist;

  const addTracksToCollection = useCallback(
    async (c: Pick<Collection, 'id' | 'name'>, tracks: Track[]) => {
      try {
        await addToCollection(c.id, tracks);
      } catch (e) {
        pushToast(errorText(t, e), 'error');
        return false;
      }
      pushToast(
        t.ctxAddedToCollection.replace('{name}', () => c.name),
        'success'
      );
      return true;
    },
    [t]
  );
  /** Z kontem na listę YouTube Music „Odcinki na później”, bez konta do kolekcji o tej nazwie. */
  const saveForLater = useCallback(
    async (track: Track) => {
      rememberEpisode(track, episodeStart(track));
      const name = t.episodesLater;
      try {
        if (!libAuthed) {
          const id =
            libCollections.find((c) => c.name === name)?.id ?? (await saveCollection(null, name));
          await addTracksToCollection({ id, name }, [track]);
          return;
        }
        await saveEpisode(track.id, lang);
        pushToast(t.episodeSaved, 'success');
      } catch (e) {
        pushToast(errorText(t, e), 'error');
      }
    },
    [t, lang, libAuthed, libCollections, addTracksToCollection]
  );
  const addTracksToPlaylist = useCallback(
    async (pl: Track, tracks: Track[]) => {
      if (tracks.length === 1) return addCurrentToPlaylist(pl, false, tracks[0]);
      const ids = tracks.map((x) => x.id).filter(isYouTubeVideoId);
      try {
        const added = await addMissingTracks(pl.id, ids, lang);
        pushToast(
          (added
            ? t.pmAdded.replace('{count}', () => tracksLabel(added, t))
            : t.alreadyInPlaylist
          ).replace('{name}', () => pl.title),
          added ? 'success' : 'info'
        );
        return true;
      } catch {
        pushToast(t.addToPlaylistFailed, 'error');
        return false;
      }
    },
    [addCurrentToPlaylist, lang, t]
  );
  const listTargets = useMemo<ListTarget[]>(
    () => [
      // bez konta zostają kolekcje z Mojej biblioteki, więc lista nigdy nie jest pusta
      ...(libAuthed
        ? userPlaylists
            .filter((pl) => isEditablePlaylist(pl.id))
            .map((pl) => ({
              key: pl.id,
              section: 'YouTube Music',
              label: pl.title,
              online: true,
              add: (tracks: Track[]) => addTracksToPlaylist(pl, tracks),
            }))
        : []),
      ...libCollections.map((c) => ({
        key: `collection:${c.id}`,
        section: t.libCollections,
        label: collectionLabel(plShelf, c),
        add: (tracks: Track[]) => addTracksToCollection(c, tracks),
      })),
      {
        key: 'collection:new',
        section: t.libCollections,
        label: t.libNewCollection,
        add: async (tracks: Track[]) => {
          setNewCollectionFor(tracks);
          return true;
        },
      },
    ],
    [
      t,
      libAuthed,
      userPlaylists,
      libCollections,
      plShelf,
      addTracksToPlaylist,
      addTracksToCollection,
      setNewCollectionFor,
    ]
  );
  // menu zostaje otwarte, więc jednym otwarciem można dodać utwór do kilku playlist
  const [plAdded, setPlAdded] = useState<string[]>([]);
  const [plLast, setPlLast] = useState(lastPlaylist);
  const pickPlaylist = (key: string, add: () => Promise<boolean>) => {
    if (plAdded.includes(key)) return;
    void add().then((ok) => {
      if (!ok) return;
      rememberPlaylist(key);
      setPlAdded((a) => [...a, key]);
    });
  };
  const ctxPick = (key: string, track: Track, add: () => Promise<boolean>) => {
    if (ctxMenu?.added?.includes(key)) return;
    void add().then((ok) => {
      if (!ok) return;
      rememberPlaylist(key);
      setCtxMenu((m) =>
        m && m.track.id === track.id ? { ...m, added: [...(m.added ?? []), key] } : m
      );
    });
  };

  const leaveDeletedPlaylist = (id: string) => {
    if (!isViewingPlaylist(activeTab, activeMood, id)) return;
    ++feedSeqRef.current.mood;
    setSections([]);
    setBrowseTitle(null);
    setBrowseEmptyKind(null);
    setActiveMood(null);
    navigateTo('library');
  };
  const refreshPlaylists = () => {
    void loadUserPlaylists();
    if (activeTab === 'library') void loadLibrary(libCategory);
  };
  const renameOwnPlaylist = async (pl: Track, title: string) => {
    const own = collectionOf(pl.id);
    if (own !== null) {
      await renameCollection(own, title);
      return pushToast(translations[lang].playlistRenamed, 'success');
    }
    await renamePlaylist(pl.id, title, lang);
    const renamed = (list: Track[]) => list.map((p) => (p.id === pl.id ? { ...p, title } : p));
    setUserPlaylists(renamed);
    setLibSections((prev) => prev.map((sec) => ({ ...sec, items: renamed(sec.items) })));
    if (playingFromIdRef.current === toPlainPlaylistId(pl.id)) setPlayingFrom(title);
    pushToast(translations[lang].playlistRenamed, 'success');
    refreshPlaylists();
  };
  const deleteOwnPlaylist = async (pl: Track) => {
    const own = collectionOf(pl.id);
    if (own !== null) {
      await deleteCollection(own);
      if (libView === pl.id) openLibrary('collections');
      return pushToast(translations[lang].playlistDeleted, 'success');
    }
    const plain = toPlainPlaylistId(pl.id);
    await deletePlaylist(pl.id, lang);
    setUserPlaylists((prev) => prev.filter((p) => p.id !== pl.id));
    setLibSections((prev) =>
      prev.map((sec) => ({
        ...sec,
        items: sec.items.filter((p) => toPlainPlaylistId(p.id) !== plain),
      }))
    );
    if (playingFromIdRef.current === plain) {
      playingFromIdRef.current = null;
      setPlayingFrom(null);
    }
    leaveDeletedPlaylist(pl.id);
    pushToast(translations[lang].playlistDeleted, 'success');
    refreshPlaylists();
  };

  return {
    addCurrentToPlaylist,
    addTracksToCollection,
    saveForLater,
    listTargets,
    plAdded,
    setPlAdded,
    plLast,
    setPlLast,
    pickPlaylist,
    ctxPick,
    leaveDeletedPlaylist,
    renameOwnPlaylist,
    deleteOwnPlaylist,
  };
}

export type PlaylistTargets = ReturnType<typeof usePlaylistTargets>;
