import {
  type Dispatch,
  type SetStateAction,
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
} from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  getTrackLikeStatus,
  nextLikeStatus,
  SessionExpiredError,
  setTrackRating,
  type Track,
  type TrackLikeStatus,
} from '../api/youtube';
import { pushToast } from '../components/Toast';
import { type Language, type Strings, translations } from '../i18n';
import { pluginManager } from '../plugins';
import { PLAN_CHANGED_EVENT } from '../plugins/crossfade';
import { dropLiked } from '../plugins/downloadMarks';
import { markDisliked, skipIfDisliked } from '../plugins/skipDisliked';
import { isYouTubeVideoId } from '../utils/covers';
import { FAVORITES_MAX } from '../utils/favorites';
import type { LibraryState } from './useLibraryState';
import type { PlayerState } from './usePlayerState';

interface RatingsDeps {
  player: PlayerState;
  library: LibraryState;
  trackRating: TrackLikeStatus;
  setTrackRatingState: Dispatch<SetStateAction<TrackLikeStatus>>;
  lang: Language;
  t: Strings;
}

export function useRatings({
  player,
  library,
  trackRating,
  setTrackRatingState,
  lang,
  t,
}: RatingsDeps) {
  const { currentTrack } = player;
  const {
    libAuthed,
    setSessionExpired,
    savedTracks,
    setSavedTracks,
    setAccountLikes,
    likedIdSet,
    likedIdSetRef,
    likesAtRef,
  } = library;
  const ratingReqRef = useRef(0);
  const fetchTrackRating = useEffectEvent((id: string, req: number) => {
    getTrackLikeStatus(id, lang)
      .then((st) => {
        if (!st || req !== ratingReqRef.current) return;
        setTrackRatingState(st);
        // kciuk w dół dany na koncie poza Zenithem baza zna dopiero z tej odpowiedzi
        if (st === 'DISLIKE') {
          markDisliked(id, true);
          if (pluginManager.isEnabled('skip-disliked')) skipIfDisliked(id);
        }
      })
      .catch(() => undefined);
  });
  useEffect(() => {
    const id = currentTrack?.id;
    const req = ++ratingReqRef.current;
    setTrackRatingState(id && likedIdSetRef.current.has(id) ? 'LIKE' : 'INDIFFERENT');
    if (!id || !libAuthed || !isYouTubeVideoId(id)) return;
    fetchTrackRating(id, req);
  }, [currentTrack?.id, libAuthed, likedIdSetRef, setTrackRatingState]);

  useEffect(() => {
    const id = currentTrack?.id;
    if (id && likedIdSet.has(id)) setTrackRatingState((r) => (r === 'DISLIKE' ? r : 'LIKE'));
  }, [likedIdSet, currentTrack?.id, setTrackRatingState]);

  const ratingWantRef = useRef(new Map<string, TrackLikeStatus>());
  const ratingChainRef = useRef(new Map<string, Promise<unknown>>());
  const applyTrackRating = useCallback(
    (next: TrackLikeStatus, picked?: Track, batch?: { tail: Promise<unknown> }) => {
      const src = picked ?? currentTrack;
      if (!src) return;
      const track: Track = {
        id: src.id,
        type: 'track',
        title: src.title,
        artist: src.artist,
        cover: src.cover,
        coverSmall: src.coverSmall,
        coverLarge: src.coverLarge,
        artistId: src.artistId,
        albumId: src.albumId,
        album: src.album,
        explicit: src.explicit,
      };
      const wasSaved = savedTracks.some((x) => x.id === track.id);
      // stan serduszka w odtwarzaczu dotyczy tylko bieżącego utworu, nie tego z menu kontekstowego
      if (track.id === currentTrack?.id) {
        ratingReqRef.current += 1;
        setTrackRatingState(next);
      }
      void invoke('db_rate', {
        videoId: track.id,
        rating: next === 'LIKE' ? 1 : next === 'DISLIKE' ? -1 : 0,
        title: track.title,
        artist: track.artist,
      }).catch(() => undefined);
      markDisliked(track.id, next === 'DISLIKE');
      // bez okna Rust pomija utwory z listy w planie, więc nowa ocena musi do niego dojść
      window.dispatchEvent(new Event(PLAN_CHANGED_EVENT));
      if (
        next === 'DISLIKE' &&
        track.id === currentTrack?.id &&
        pluginManager.isEnabled('skip-disliked')
      )
        skipIfDisliked(track.id);
      if (next !== 'LIKE') {
        dropLiked(track.id);
        setAccountLikes((prev) =>
          prev.some((x) => x.id === track.id) ? prev.filter((x) => x.id !== track.id) : prev
        );
      }
      if (next === 'LIKE' && !wasSaved) {
        pushToast(
          savedTracks.length >= FAVORITES_MAX ? t.favsFull : t.addedToFavs,
          'success',
          1800
        );
        setSavedTracks((prev) => [track, ...prev]);
      } else if (next !== 'LIKE' && wasSaved) {
        if (!batch) pushToast(t.removedFromFavs, 'success', 1800);
        setSavedTracks((prev) => prev.filter((x) => x.id !== track.id));
      }
      likesAtRef.current = 0;
      if (libAuthed && isYouTubeVideoId(track.id)) {
        // szybkie podwójne kliknięcie wysłałoby like i removelike naraz; serwer mógłby skończyć na złym
        const want = ratingWantRef.current;
        want.set(track.id, next);
        const own = ratingChainRef.current.get(track.id) ?? Promise.resolve();
        // setki ocen naraz YouTube odrzuca, więc idą jedna po drugiej
        const prev = batch ? own.then(() => batch.tail) : own;
        const job = prev
          .then(() => (want.get(track.id) === next ? setTrackRating(track.id, next, lang) : null))
          .catch((e) => {
            if (e instanceof SessionExpiredError) {
              setSessionExpired(true);
              pushToast(translations[lang].sessionExpired, 'error');
              return;
            }
            pushToast(
              translations[lang][next === 'DISLIKE' ? 'dislikeSyncFailed' : 'likeSyncFailed'],
              'error'
            );
          });
        ratingChainRef.current.set(track.id, job);
        if (batch) batch.tail = job;
        void job.then(() => {
          if (ratingChainRef.current.get(track.id) !== job) return;
          ratingChainRef.current.delete(track.id);
          want.delete(track.id);
        });
      }
    },
    [
      t,
      currentTrack,
      savedTracks,
      likesAtRef,
      libAuthed,
      setTrackRatingState,
      setAccountLikes,
      setSavedTracks,
      lang,
      setSessionExpired,
    ]
  );

  const toggleSave = useCallback(() => {
    const liked = trackRating === 'LIKE' || savedTracks.some((x) => x.id === currentTrack?.id);
    applyTrackRating(liked ? 'INDIFFERENT' : 'LIKE');
  }, [applyTrackRating, savedTracks, currentTrack, trackRating]);

  const toggleDislike = useCallback(() => {
    if (!currentTrack) return;
    const next = nextLikeStatus(trackRating, 'dislike');
    applyTrackRating(next);
    pushToast(next === 'DISLIKE' ? t.disliked : t.dislikeRemoved, 'success', 1800);
  }, [applyTrackRating, currentTrack, trackRating, t]);

  return { applyTrackRating, toggleSave, toggleDislike };
}

export type Ratings = ReturnType<typeof useRatings>;
