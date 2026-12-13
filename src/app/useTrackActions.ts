import { useCallback } from 'react';
import { addTracks, removeTracks } from '../api/playlistManager';
import { getArtistPage, getRadioTracks, getTrackRefs, type Track } from '../api/youtube';
import { pushToast } from '../components/Toast';
import { useLatest } from '../hooks/useLatest';
import type { Language, Strings } from '../i18n';
import { pluginManager } from '../plugins';
import { isBlocked, readBlocked, saveBlocked, skipCurrent } from '../plugins/blockArtists';
import { filtersChanged } from '../plugins/hiddenTracks';
import { replaceUpcoming } from '../utils/playback';
import { tracksLabel } from '../utils/playlists';
import { insertAdded } from '../utils/queue';
import type { AutoplayRadio } from './useAutoplayRadio';
import type { Controls } from './useControls';
import type { FeedState } from './useFeedState';
import type { PlayerState } from './usePlayerState';
import type { PlayItems } from './usePlayItems';
import type { TrackFilterState } from './useTrackFilter';
import type { TrackMenuState } from './useTrackMenu';

interface TrackActionsDeps {
  feeds: FeedState;
  player: PlayerState;
  lang: Language;
  t: Strings;
  filter: TrackFilterState;
  resetRadio: () => void;
  loadRadioChips: (videoId: string, playlistId: string) => void;
  playItems: PlayItems;
  autoplay: AutoplayRadio;
  controls: Controls;
  menu: TrackMenuState;
}

export function useTrackActions({
  feeds,
  player,
  lang,
  t,
  filter,
  resetRadio,
  loadRadioChips,
  playItems,
  autoplay,
  controls,
  menu,
}: TrackActionsDeps) {
  const { radioLangRef } = autoplay;
  const { handleItemClick } = playItems;
  const {
    isPlayingRef,
    currentTrackIdRef,
    collectionReqRef,
    queueRef,
    queueIndexRef,
    setQueue,
    setShuffleOn,
    originalQueueRef,
    playingFromIdRef,
    playingAlbumRef,
    setPlayingFrom,
  } = player;
  const { keepTrack } = filter;
  const { currentTrackLatest } = menu;
  const { feedSeqRef, setSections } = feeds;
  const { handleItemClickRef } = controls;

  // samo id z linku: radio zaczyna od tego utworu (dla teledysku od jego wersji audio), a dalej daje kolejkę
  const startFromVideoRef = useLatest(async (id: string, polite: boolean) => {
    const list = await getRadioTracks(id, radioLangRef.current, true).catch(() => []);
    const seed = list.find((x) => x.id === id) ?? list[0];
    if (!seed) return false;
    const start = () => {
      // handleItemClick czyści przełączniki od razu, więc te ładowane po nim należą już do tego radia
      const started = handleItemClick(seed, undefined, list);
      loadRadioChips(seed.id, `RDAMVM${seed.id}`);
      return started;
    };
    if (polite && isPlayingRef.current && insertTrack(seed, true)) {
      pushToast(
        t.ctxQueuedNext.replace('{title}', () => seed.title),
        'info',
        3200,
        {
          label: t.play,
          labelKey: 'play',
          onClick: () => void start(),
        }
      );
      return true;
    }
    await start();
    return true;
  });
  const startRadio = async (track: Track) => {
    const failed = () => pushToast(t.radioFailed, 'error');
    if (track.id !== currentTrackIdRef.current) {
      if (!(await startFromVideoRef.current(track.id, false))) failed();
      return;
    }
    const req = ++collectionReqRef.current;
    const list = await getRadioTracks(track.id, lang).catch(() => []);
    if (!list.length) return failed();
    if (req !== collectionReqRef.current || track.id !== currentTrackIdRef.current) return;
    // to, co gra, leci dalej; radio zastępuje tylko resztę kolejki
    const next = replaceUpcoming(queueRef.current, queueIndexRef.current, list.filter(keepTrack));
    queueRef.current = next;
    setQueue(next);
    setShuffleOn(false);
    originalQueueRef.current = null;
    playingFromIdRef.current = null;
    playingAlbumRef.current = false;
    setPlayingFrom(null);
    resetRadio();
    loadRadioChips(track.id, `RDAMVM${track.id}`);
    pushToast(
      t.radioStarted.replace('{title}', () => track.title),
      'success'
    );
  };

  const blockTrackArtist = async (track: Track) => {
    let name = track.artist.split(' • ')[0].trim();
    // „Simon & Garfunkel” to jeden wykonawca, „A, B” dwóch; rozstrzyga nazwa ze strony pierwszego z nich
    if (/,| & /.test(name)) {
      const refs = track.artistId
        ? track
        : await getTrackRefs(track.id, lang).catch(() => ({}) as Partial<Track>);
      const page = refs.artistId
        ? await getArtistPage(refs.artistId, lang).catch(() => null)
        : null;
      name = page?.header?.name.trim() || name;
    }
    if (!name) return;
    const before = { list: readBlocked(), on: pluginManager.isEnabled('block-artists') };
    const apply = (list: string[], on: boolean) => {
      saveBlocked(list);
      pluginManager.setEnabled('block-artists', on);
      filtersChanged();
    };
    apply(isBlocked(name, before.list) ? before.list : [...before.list, name], true);
    if (isBlocked(currentTrackLatest.current?.artist ?? '', [name])) skipCurrent();
    pushToast(
      t.artistBlocked.replace('{artist}', () => name),
      'success',
      6000,
      { label: t.undo, labelKey: 'undo', onClick: () => apply(before.list, before.on) }
    );
  };

  const removeFromOpenPlaylist = async (tracks: Track[], list: Track) => {
    const page = feedSeqRef.current.mood;
    const edit = (change: (items: Track[]) => Track[]) => {
      if (page === feedSeqRef.current.mood)
        setSections((prev) => prev.map((s) => ({ ...s, items: change(s.items) })));
    };
    const ids = tracks.map((x) => x.id);
    let gone: string[];
    try {
      gone = await removeTracks(list.id, ids, lang);
      if (!gone.length) throw new Error('not on the list');
    } catch {
      pushToast(t.pmActionFailed, 'error');
      return false;
    }
    edit((items) => {
      const left = [...gone];
      return items.filter((i) => {
        const at = left.indexOf(i.id);
        if (at >= 0) left.splice(at, 1);
        return at < 0;
      });
    });
    const back = tracks.filter((x) => gone.includes(x.id));
    const undo = () =>
      void addTracks(
        list.id,
        back.map((x) => x.id),
        lang,
        true
      ).then(
        () => edit((items) => [...items, ...back]),
        () => pushToast(t.addToPlaylistFailed, 'error')
      );
    pushToast(
      tracks.length > 1
        ? t.pmRemoved.replace('{count}', () => tracksLabel(gone.length, t))
        : t.removedFromPlaylist.replace('{name}', () => list.title),
      'success',
      6000,
      { label: t.undo, labelKey: 'undo', onClick: undo }
    );
    return true;
  };
  // pusta kolejka nie ma „po bieżącym”, więc utwór po prostu zaczyna grać; true znaczy, że trafił do kolejki
  const insertTrack = useCallback(
    (t: Track | Track[], next: boolean) => {
      const add = [t].flat();
      const q = queueRef.current;
      if (!add.length) return false;
      if (!q.length || !currentTrackIdRef.current) {
        void handleItemClickRef.current(add[0], undefined, add.length > 1 ? add : undefined);
        return false;
      }
      const nq = insertAdded(q, queueIndexRef.current, add, next);
      queueRef.current = nq;
      setQueue(nq);
      return true;
    },
    [queueRef, currentTrackIdRef, queueIndexRef, setQueue, handleItemClickRef]
  );

  return { startFromVideoRef, startRadio, blockTrackArtist, removeFromOpenPlaylist, insertTrack };
}

export type TrackActions = ReturnType<typeof useTrackActions>;
