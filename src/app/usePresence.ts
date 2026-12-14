import { useCallback, useEffect, useEffectEvent, useRef } from 'react';
import { pluginManager } from '../plugins';
import { trackCover } from '../utils/covers';
import type { CastState } from './useCastState';
import type { PlayerState } from './usePlayerState';
import type { PluginStatesBag } from './usePluginStates';

interface PresenceDeps {
  plugins: PluginStatesBag;
  player: PlayerState;
  castState: CastState;
}

export function usePresence({ plugins, player, castState }: PresenceDeps) {
  const { pluginStates, discordClientId } = plugins;
  const { currentTrack, audio, playingFrom, progressRef } = player;
  const duration = player.duration.useValue();
  const isPlaying = player.playing.useValue();
  const { playbackTime, castActiveRef } = castState;

  const presenceSyncRef = useRef({ sentAt: 0, sentPos: 0 });
  const broadcastPlayback = useCallback(() => {
    if (!currentTrack) {
      pluginManager.notifyNowPlaying(null);
      pluginManager.notifyTrackChange(null);
      return;
    }
    const position = playbackTime();
    presenceSyncRef.current = { sentAt: Date.now(), sentPos: position };
    const info = {
      id: currentTrack.id,
      title: currentTrack.title,
      // wiersz wyszukiwania niesie w artyście też album; scrobble, MediaSession i Discord dostają samego wykonawcę
      artist: currentTrack.artist.split(' • ')[0],
      duration:
        !castActiveRef.current && isFinite(audio.duration) && audio.duration > 0
          ? audio.duration
          : duration,
      position,
      isPlaying,
      coverUrl: trackCover(currentTrack),
      context: playingFrom || undefined,
      artistId: currentTrack.artistId,
      album: currentTrack.album,
    };
    pluginManager.notifyNowPlaying(info);
    pluginManager.notifyTrackChange(info);
  }, [audio, currentTrack, duration, isPlaying, playingFrom, playbackTime, castActiveRef]);

  const broadcastOnChange = useEffectEvent(() => broadcastPlayback());
  const discordOn = Boolean(pluginStates['discord-rpc']);
  // włączenie statusu albo nowe ID w trakcie utworu ma zadziałać od razu, nie dopiero przy następnym
  useEffect(() => {
    broadcastOnChange();
  }, [
    currentTrack?.id,
    currentTrack?.title,
    currentTrack?.artist,
    isPlaying,
    discordOn,
    discordClientId,
  ]);

  useEffect(() => {
    pluginManager.notifyPlayState(isPlaying);
  }, [isPlaying]);

  useEffect(() => {
    if (!currentTrack || !isPlaying) return;
    const iv = window.setInterval(() => {
      const { sentAt, sentPos } = presenceSyncRef.current;
      const expected = sentPos + (Date.now() - sentAt) / 1000;
      if (Math.abs(progressRef.current - expected) > 4) broadcastPlayback();
    }, 3000);
    return () => window.clearInterval(iv);
  }, [currentTrack, isPlaying, broadcastPlayback, progressRef]);

  useEffect(() => {
    return () => {
      pluginManager.notifyNowPlaying(null);
      pluginManager.notifyTrackChange(null);
    };
  }, []);
}
