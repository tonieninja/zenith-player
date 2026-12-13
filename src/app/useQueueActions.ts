import { type RefObject, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  QUEUE_SORT_MAX,
  type QueueSortBy,
  readFeel,
  sortUpcoming,
  type TrackFeel,
} from '../api/feel';
import { listCollections, saveAsPlaylist } from '../api/library';
import type { Track } from '../api/youtube';
import { pushToast } from '../components/Toast';
import { type Language, type Strings, translations } from '../i18n';
import { type ListTarget, setListActions } from '../utils/listActions';
import { tracksLabel } from '../utils/playlists';
import { playLogSwitch } from '../utils/playLog';
import { addedEnd, dropFromQueue, moveInQueue } from '../utils/queue';
import type { Controls } from './useControls';
import type { Dialogs } from './useDialogs';
import type { LibraryActions } from './useLibrary';
import type { LibraryState } from './useLibraryState';
import type { Playback } from './usePlayback';
import type { PlayerState } from './usePlayerState';
import type { ProgressUi } from './useProgressPaint';
import type { TrackActions } from './useTrackActions';

interface QueueActionsDeps {
  player: PlayerState;
  dialogs: Dialogs;
  library: LibraryState;
  lang: Language;
  t: Strings;
  libraryActions: LibraryActions;
  progressUi: ProgressUi;
  playback: Playback;
  listTargets: ListTarget[];
  controls: Controls;
  loadTrackRef: RefObject<
    (
      track: Track,
      autoPlay?: boolean,
      fadeSeconds?: number,
      startAt?: number,
      adopt?: boolean
    ) => Promise<void>
  >;
  trackActions: TrackActions;
}

export function useQueueActions({
  player,
  dialogs,
  library,
  lang,
  t,
  libraryActions,
  progressUi,
  playback,
  listTargets,
  controls,
  loadTrackRef,
  trackActions,
}: QueueActionsDeps) {
  const {
    collectionReqRef,
    queueIndexRef,
    queue,
    queueIndex,
    isPlayingRef,
    queueRef,
    setQueue,
    setQueueIndex,
    loadGenRef,
    audio,
    setCurrentTrack,
    setIsPlaying,
    setBuffering,
    setDuration,
    progressRef,
  } = player;
  const { playByIndexRef } = playback;
  const { insertTrack } = trackActions;
  const { setLibCollections, setQueueOpen } = dialogs;
  const { togglePlayRef } = controls;
  const { paintProgressUiRef } = progressUi;
  const { libAuthedRef } = library;
  const { loadUserPlaylists } = libraryActions;
  const [sortProgress, setSortProgress] = useState<{ done: number; total: number } | null>(null);
  const sortBusyRef = useRef(false);

  // jak w szufladzie kolejki: pozycja zamiast id, bez gubienia losowania, trybu albumu i historii
  const playUpNext = useCallback(
    (i: number) => {
      ++collectionReqRef.current;
      void playByIndexRef.current(queueIndexRef.current + 1 + i);
    },
    [collectionReqRef, queueIndexRef, playByIndexRef]
  );
  const upNextTracks = useMemo(
    () => queue.slice(queueIndex + 1, queueIndex + 51),
    [queue, queueIndex]
  );

  const queueCollection = useCallback(
    (tracks: Track[], title: string) => {
      if (!insertTrack(tracks, false)) return;
      pushToast(
        translations[lang].ctxQueued.replace('{title}', () => title),
        'success'
      );
    },
    [insertTrack, lang]
  );

  useEffect(() => {
    setListActions({
      t,
      targets: listTargets,
      enqueue: (tracks) =>
        queueCollection(
          tracks,
          tracks.length > 1 ? tracksLabel(tracks.length, t) : tracks[0].title
        ),
      refresh: () => void listCollections().then(setLibCollections),
    });
  }, [t, listTargets, queueCollection, setLibCollections]);

  // szuflada kolejki jest w memo; akcje czytają stan z refów, więc pisanie w wyszukiwarce jej nie renderuje
  const queueActions = useMemo(
    () => ({
      close: () => setQueueOpen(false),
      select: (idx: number) => {
        ++collectionReqRef.current;
        if (idx !== queueIndexRef.current) void playByIndexRef.current(idx);
        else if (!isPlayingRef.current) void togglePlayRef.current();
      },
      remove: (idx: number | number[]) => {
        const next = dropFromQueue(queueRef.current, queueIndexRef.current, [idx].flat());
        if (next.queue.length === queueRef.current.length) return;
        queueRef.current = next.queue;
        queueIndexRef.current = next.index;
        setQueue(next.queue);
        setQueueIndex(next.index);
        if (next.queue.length === 0) {
          ++loadGenRef.current;
          playLogSwitch(null);
          audio.pause();
          audio.src = '';
          setCurrentTrack(null);
          setIsPlaying(false);
          setBuffering(false);
          setDuration(0);
          progressRef.current = 0;
          paintProgressUiRef.current(0, 0);
        } else if (next.swapped) {
          void loadTrackRef.current(next.queue[next.index], next.follows && isPlayingRef.current);
        }
      },
      reorder: (from: number, to: number) => {
        const prev = queueRef.current;
        if (from === to || from < 0 || to < 0 || from >= prev.length || to >= prev.length) return;
        const moved = moveInQueue(prev, queueIndexRef.current, from, to);
        queueRef.current = moved.queue;
        queueIndexRef.current = moved.index;
        setQueue(moved.queue);
        setQueueIndex(moved.index);
      },
      sort: async (by: QueueSortBy) => {
        // dołożone zostają na początku; układamy je dopiero, gdy za nimi nic nie ma
        const before = () => {
          const end = addedEnd(queueRef.current, queueIndexRef.current);
          return end < queueRef.current.length ? end - 1 : queueIndexRef.current;
        };
        const idx = before();
        const part = queueRef.current.slice(idx + 1, idx + 1 + QUEUE_SORT_MAX);
        if (sortBusyRef.current || part.length < 2) return;
        sortBusyRef.current = true;
        const feel = new Map<string, TrackFeel>();
        setSortProgress({ done: 0, total: part.length });
        await readFeel(part, [by], (track, f) => {
          if (f) feel.set(track.id, f);
          setSortProgress({ done: feel.size, total: part.length });
        });
        sortBusyRef.current = false;
        setSortProgress(null);
        const known = [...feel.values()].some((f) => (by === 'tempo' ? f.bpm : f.genre) != null);
        if (!known) {
          pushToast(t.queueSortNone, 'error');
          return;
        }
        // kolejka mogła się zmienić w trakcie analizy, więc układamy tę aktualną
        const sorted = sortUpcoming(queueRef.current, before(), feel, by);
        queueRef.current = sorted;
        setQueue(sorted);
        pushToast(t.queueSorted.replace('{n}', String(part.length)), 'success');
      },
      removePlayed: () => {
        const at = queueIndexRef.current;
        const played = queueRef.current.slice(0, at);
        const current = queueRef.current[at];
        const set = (next: Track[], index: number) => {
          queueRef.current = next;
          queueIndexRef.current = index;
          setQueue(next);
          setQueueIndex(index);
        };
        set(queueRef.current.slice(at), 0);
        pushToast(t.queuePlayedRemoved, 'success', 6000, {
          label: t.undo,
          labelKey: 'undo',
          onClick: () => {
            // w międzyczasie mogła ruszyć inna kolejka i te utwory już do niej nie należą
            if (queueRef.current.includes(current))
              set([...played, ...queueRef.current], queueIndexRef.current + played.length);
          },
        });
      },
      save: async () => {
        const date = new Intl.DateTimeFormat(lang, { dateStyle: 'long' }).format(new Date());
        const name = t.queueSaveName.replace('{date}', () => date);
        try {
          await saveAsPlaylist(name, queueRef.current, libAuthedRef.current, lang);
          pushToast(
            t.recapSaved.replace('{name}', () => name),
            'success'
          );
          void loadUserPlaylists();
        } catch {
          pushToast(t.recapSaveFailed, 'error');
        }
      },
      clear: () => {
        const before = queueRef.current;
        const beforeIndex = queueIndexRef.current;
        const current = queueRef.current[queueIndexRef.current];
        if (current) {
          setQueue([current]);
          queueRef.current = [current];
          setQueueIndex(0);
          queueIndexRef.current = 0;
        } else {
          setQueue([]);
          queueRef.current = [];
          setQueueIndex(0);
        }
        pushToast(t.queueCleared, 'success', 6000, {
          label: t.undo,
          labelKey: 'undo',
          onClick: () => {
            // cofamy tylko, gdy od wyczyszczenia nikt nie ruszył kolejki
            const now = queueRef.current;
            if (now.length > 1 || now[0] !== current) return;
            queueRef.current = before;
            queueIndexRef.current = beforeIndex;
            setQueue(before);
            setQueueIndex(beforeIndex);
          },
        });
      },
    }),
    [
      t,
      setQueueOpen,
      collectionReqRef,
      queueIndexRef,
      isPlayingRef,
      togglePlayRef,
      queueRef,
      setQueue,
      setQueueIndex,
      loadGenRef,
      audio,
      setCurrentTrack,
      setIsPlaying,
      setBuffering,
      setDuration,
      progressRef,
      paintProgressUiRef,
      loadTrackRef,
      lang,
      libAuthedRef,
      loadUserPlaylists,
      playByIndexRef,
    ]
  );

  return { sortProgress, playUpNext, upNextTracks, queueCollection, queueActions };
}

export type QueueView = ReturnType<typeof useQueueActions>;
