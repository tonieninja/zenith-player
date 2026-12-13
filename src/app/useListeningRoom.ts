import { type RefObject, useEffect, useEffectEvent, useState } from 'react';
import type { Track } from '../api/youtube';
import { type Language, translations } from '../i18n';
import { pluginManager } from '../plugins';
import {
  broadcastRoom,
  createRoomFollower,
  getRoomCode,
  isRoomHost,
  registerRoomStatusHandler,
  registerRoomSyncHandler,
  unregisterRoomSyncHandler,
} from '../plugins/listeningRoom';
import { trackCover } from '../utils/covers';
import type { CastState } from './useCastState';
import type { Playback } from './usePlayback';
import type { PlayerState } from './usePlayerState';
import type { PluginStatesBag } from './usePluginStates';
import type { SeekControls } from './useSeek';

interface ListeningRoomDeps {
  plugins: PluginStatesBag;
  seek: SeekControls;
  player: PlayerState;
  lastRoomPushRef: RefObject<number>;
  castState: CastState;
  langRef: RefObject<Language>;
  playback: Playback;
}

export function useListeningRoom({
  plugins,
  seek,
  player,
  lastRoomPushRef,
  castState,
  langRef,
  playback,
}: ListeningRoomDeps) {
  const { pluginStates } = plugins;
  const { seekTo } = seek;
  const { currentTrack, audio, currentTrackIdRef, queueRef, setQueue } = player;
  const isPlaying = player.playing.useValue();
  const { playbackTime } = castState;
  const { playByIndex } = playback;
  const [roomSyncTick, setRoomSyncTick] = useState(0);

  useEffect(() => {
    registerRoomStatusHandler(() => setRoomSyncTick((n) => n + 1));
  }, []);

  const listeningRoomOn = pluginStates['listening-room'];
  const pushRoomTrack = useEffectEvent(() => {
    if (!pluginManager.isEnabled('listening-room') || !isRoomHost() || !currentTrack) return;
    lastRoomPushRef.current = Date.now();
    void broadcastRoom({
      trackId: currentTrack.id,
      title: currentTrack.title,
      artist: currentTrack.artist,
      coverUrl: trackCover(currentTrack),
      position: playbackTime(),
      isPlaying,
      hostId: getRoomCode(),
    });
  });
  useEffect(() => {
    pushRoomTrack();
  }, [listeningRoomOn, currentTrack?.id, isPlaying, roomSyncTick, audio]);

  useEffect(() => {
    if (!pluginManager.isEnabled('listening-room')) {
      unregisterRoomSyncHandler();
      return;
    }
    const follow = createRoomFollower({
      trackId: () => currentTrackIdRef.current,
      open: (state, at) => {
        let q = queueRef.current;
        let idx = q.findIndex((t) => t.id === state.trackId);
        if (idx < 0) {
          const guestTrack: Track = {
            id: state.trackId,
            type: 'track',
            title: state.title || translations[langRef.current].unknownTrack,
            artist: state.artist || translations[langRef.current].unknownArtist,
            cover: state.coverUrl || '',
            coverSmall: state.coverUrl,
            coverLarge: state.coverUrl,
          };
          q = [...q, guestTrack];
          queueRef.current = q;
          setQueue(q);
          idx = q.length - 1;
        }
        return playByIndex(idx, undefined, true, at, state.isPlaying);
      },
      time: () => audio.currentTime,
      seek: seekTo,
      paused: () => audio.paused,
      setPlaying: (on) => {
        if (on) void audio.play().catch(() => undefined);
        else audio.pause();
      },
    });
    registerRoomSyncHandler((state) => {
      if (!isRoomHost()) follow(state);
    });
    return () => unregisterRoomSyncHandler();
  }, [pluginStates, audio, playByIndex, seekTo, currentTrackIdRef, queueRef, langRef, setQueue]);
}
