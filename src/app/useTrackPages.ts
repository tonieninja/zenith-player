import { type RefObject, useCallback, useEffect, useMemo, useState } from 'react';
import { getTrackRefs, type Track } from '../api/youtube';
import { pushToast } from '../components/Toast';
import type { Language, Strings } from '../i18n';
import type { ViewTab } from '../types/views';
import { isYouTubeVideoId } from '../utils/covers';
import { showOf } from '../utils/episodes';
import { isVideoTrackId } from '../utils/tracks';
import type { PlayerState } from './usePlayerState';

interface TrackPagesDeps {
  player: PlayerState;
  activeTab: ViewTab;
  t: Strings;
  openBrowsePage: (item: Track) => void;
  openCollectionPage: (collection: Track) => Promise<void>;
  radioLangRef: RefObject<Language>;
}

export function useTrackPages({
  player,
  activeTab,
  t,
  openBrowsePage,
  openCollectionPage,
  radioLangRef,
}: TrackPagesDeps) {
  const { currentTrack } = player;
  const [lookedUpRefs, setLookedUpRefs] = useState<{
    id: string;
    refs: Pick<Track, 'artistId' | 'albumId' | 'album'>;
  } | null>(null);
  const currentRefs = useMemo((): Pick<Track, 'artistId' | 'albumId' | 'album'> | undefined => {
    if (!currentTrack) return undefined;
    const looked = lookedUpRefs?.id === currentTrack.id ? lookedUpRefs.refs : {};
    return {
      artistId: currentTrack.artistId ?? looked.artistId,
      albumId: currentTrack.albumId ?? looked.albumId,
      album: currentTrack.album ?? looked.album,
    };
  }, [currentTrack, lookedUpRefs]);
  const refsTrackId =
    currentTrack && !currentTrack.albumId && isYouTubeVideoId(currentTrack.id)
      ? currentTrack.id
      : null;
  // starsze utwory i wiersze z półki wykonawcy nie mają albumu; dociągamy go tylko, gdy widać odtwarzacz
  useEffect(() => {
    if (activeTab !== 'player' || !refsTrackId) return;
    let live = true;
    void getTrackRefs(refsTrackId, radioLangRef.current)
      .then((refs) => live && setLookedUpRefs({ id: refsTrackId, refs }))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [activeTab, refsTrackId, radioLangRef]);

  const openTrackArtist = useCallback(
    async (picked?: Track) => {
      const track = picked ?? currentTrack;
      if (!track) return;
      const show = showOf(track);
      if (show) {
        const { artist, cover, coverSmall, coverLarge } = track;
        const page = { id: show, type: 'podcast' as const, title: artist, artist: '' };
        return openCollectionPage({ ...page, cover, coverSmall, coverLarge });
      }
      const known = picked ?? currentRefs;
      const lookupId = picked ? picked.id : refsTrackId;
      const refs: Pick<Track, 'artistId'> = known?.artistId
        ? known
        : lookupId
          ? await getTrackRefs(lookupId, radioLangRef.current).catch(() => ({}))
          : {};
      if (!refs.artistId) return;
      const name = track.artist.split(' • ')[0].split(/,| & /)[0].trim();
      openBrowsePage({ id: refs.artistId, type: 'artist', title: name, artist: '', cover: '' });
    },
    [currentTrack, currentRefs, refsTrackId, openBrowsePage, openCollectionPage, radioLangRef]
  );

  const openTrackAlbum = useCallback(
    async (picked?: Track) => {
      const track = picked ?? currentTrack;
      if (!track) return;
      const known = picked ?? currentRefs;
      // wiersze z playlist i półek często nie niosą albumu; podaje go dopiero odpowiedź next dla utworu
      const refs: Pick<Track, 'albumId' | 'album'> = known?.albumId
        ? known
        : isVideoTrackId(track.id)
          ? await getTrackRefs(track.id, radioLangRef.current).catch(() => ({}))
          : {};
      if (!refs.albumId) {
        pushToast(t.ctxAlbumNotFound);
        return;
      }
      void openCollectionPage({
        id: refs.albumId,
        type: 'album',
        title: refs.album || '',
        // wiersz wyszukiwania ma w artyście też album, a nagłówek dopisuje go jeszcze raz
        artist: track.artist.split(' • ')[0],
        cover: track.cover,
        coverSmall: track.coverSmall,
        coverLarge: track.coverLarge,
      });
    },
    [currentTrack, currentRefs, openCollectionPage, radioLangRef, t]
  );

  return { currentRefs, refsTrackId, openTrackArtist, openTrackAlbum };
}

export type TrackPages = ReturnType<typeof useTrackPages>;
