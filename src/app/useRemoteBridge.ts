import { type RefObject, useEffect } from 'react';
import { listen } from '@tauri-apps/api/event';
import { searchMusic, type Track } from '../api/youtube';
import { pushToast } from '../components/Toast';
import { useLatest } from '../hooks/useLatest';
import { errorText, type Language, translations } from '../i18n';
import { pluginManager } from '../plugins';
import { PLAN_CHANGED_EVENT } from '../plugins/crossfade';
import { saveRememberedVolume } from '../plugins/rememberVolume';
import {
  pushRemoteLyrics,
  pushRemoteMessage,
  pushRemoteState,
  registerRemotePusher,
  type RemoteCommand,
  type RemoteTrack,
  startRemote,
  stopRemote,
} from '../plugins/remoteControl';
import { sleepInMinutes, sleepSecondsLeft, subscribeSleep } from '../plugins/sleepTimer';
import { rampVolume } from '../plugins/smoothVolume';
import type { CastState } from './useCastState';
import type { Controls } from './useControls';
import type { LibraryState } from './useLibraryState';
import type { LyricsState } from './useLyricsState';
import type { Playback } from './usePlayback';
import type { PlayerState } from './usePlayerState';
import type { PluginStatesBag } from './usePluginStates';
import type { QueueModes } from './useQueueModes';
import type { TrackActions } from './useTrackActions';

interface RemoteBridgeDeps {
  plugins: PluginStatesBag;
  playback: Playback;
  modes: QueueModes;
  controls: Controls;
  trackActions: TrackActions;
  player: PlayerState;
  lyricsState: LyricsState;
  castState: CastState;
  library: LibraryState;
  langRef: RefObject<Language>;
}

export function useRemoteBridge({
  plugins,
  playback,
  modes,
  controls,
  trackActions,
  player,
  lyricsState,
  castState,
  library,
  langRef,
}: RemoteBridgeDeps) {
  const { pluginStates } = plugins;
  const { playByIndexRef } = playback;
  const { toggleShuffleRef } = modes;
  const {
    togglePlayRef,
    playNextRef,
    playPrevRef,
    seekToRef,
    toggleMuteRef,
    toggleSaveRef,
    cycleLoopRef,
    handleItemClickRef,
  } = controls;
  const { insertTrack } = trackActions;
  const {
    currentTrack,
    queue,
    queueIndex,
    volume,
    setVolume,
    isMuted,
    setIsMuted,
    shuffleOn,
    isPlayingRef,
    durationRef,
    audio,
    queueRef,
    queueIndexRef,
  } = player;
  const isPlaying = player.playing.useValue();
  const { lyrics } = lyricsState;
  const { castActiveRef, castSetVolume, playbackTime } = castState;
  const { savedTracks } = library;
  const remoteEnabled = Boolean(pluginStates['remote-control']);
  const remoteSnapRef = useLatest<() => void>(() => {
    const q = queueRef.current;
    const idx = queueIndexRef.current;
    const start = q.length > 300 ? Math.max(0, Math.min(idx - 50, q.length - 300)) : 0;
    const toRemote = (x: Track): RemoteTrack => ({
      id: x.id,
      title: x.title,
      artist: x.artist,
      cover: x.coverSmall || x.cover || '',
    });
    pushRemoteState({
      track: currentTrack
        ? { ...toRemote(currentTrack), cover: currentTrack.coverLarge || currentTrack.cover || '' }
        : null,
      isPlaying,
      position: playbackTime(),
      duration: castActiveRef.current
        ? durationRef.current
        : Number.isFinite(audio.duration)
          ? audio.duration
          : 0,
      volume,
      muted: isMuted,
      liked: currentTrack ? savedTracks.some((x) => x.id === currentTrack.id) : false,
      shuffle: shuffleOn,
      queue: q.slice(start, start + 300).map(toRemote),
      queueOffset: start,
      queueIndex: idx,
      sleepLeft: sleepSecondsLeft(),
    });
  });
  useEffect(() => {
    if (!remoteEnabled) return;
    const synced = lyrics?.synced?.map((l) => ({ time: l.time, text: l.text }));
    pushRemoteLyrics(currentTrack?.id ?? null, synced, lyrics?.text);
  }, [remoteEnabled, lyrics, currentTrack?.id]);
  useEffect(
    () =>
      subscribeSleep(() => {
        window.dispatchEvent(new Event(PLAN_CHANGED_EVENT));
        remoteSnapRef.current();
      }),
    [remoteSnapRef]
  );

  useEffect(() => {
    if (!remoteEnabled) return;
    // przeciąganie głośności zmienia stan co klatkę, a migawka niesie do 300 utworów kolejki
    const id = window.setTimeout(() => remoteSnapRef.current(), 120);
    return () => window.clearTimeout(id);
  }, [
    remoteEnabled,
    currentTrack,
    isPlaying,
    volume,
    isMuted,
    savedTracks,
    shuffleOn,
    queue,
    queueIndex,
    remoteSnapRef,
  ]);
  // pilot w telefonie i lokalne API sterują odtwarzaczem tym samym kodem
  const setVol = (v: number) => {
    if (castActiveRef.current) return castSetVolume(v);
    setVolume(v);
    rampVolume(audio, v, pluginManager.isEnabled('smooth-volume'));
    saveRememberedVolume(v);
    if (audio.muted && v > 0) {
      audio.muted = false;
      setIsMuted(false);
    }
  };
  const asTrack = (r: RemoteTrack): Track => ({
    id: r.id,
    type: 'track',
    title: r.title || translations[langRef.current].unknownTrack,
    artist: r.artist || '',
    cover: r.cover,
    coverSmall: r.cover,
    coverLarge: r.cover,
  });
  const remoteCommand = (c: RemoteCommand) => {
    switch (c.cmd) {
      case 'toggle':
        void togglePlayRef.current();
        break;
      case 'play':
        if (!isPlayingRef.current) void togglePlayRef.current();
        break;
      case 'pause':
        if (isPlayingRef.current) void togglePlayRef.current();
        break;
      case 'next':
        playNextRef.current();
        break;
      case 'prev':
        playPrevRef.current();
        break;
      case 'seek':
        seekToRef.current(Math.min(c.value, durationRef.current || c.value));
        break;
      case 'volume':
        setVol(c.value);
        break;
      case 'mute':
        toggleMuteRef.current();
        break;
      case 'like':
        toggleSaveRef.current();
        break;
      case 'shuffle':
        toggleShuffleRef.current();
        break;
      case 'loop':
        cycleLoopRef.current();
        break;
      case 'jump': {
        const q = queueRef.current;
        const i = c.id && q[c.index]?.id !== c.id ? q.findIndex((t) => t.id === c.id) : c.index;
        if (i >= 0) void playByIndexRef.current?.(i);
        break;
      }
      case 'sleep':
        sleepInMinutes(c.minutes);
        break;
      case 'playTrack':
        void handleItemClickRef.current(asTrack(c.track));
        break;
      case 'handoff': {
        const list = [c.track, ...c.next].map((h) => ({
          ...asTrack({ id: h.id, title: h.title, artist: h.artist, cover: h.cover ?? '' }),
          album: h.album,
          coverLarge: h.coverLarge ?? h.cover,
          durationSec: h.durationSec,
        }));
        void handleItemClickRef.current(list[0], undefined, list, true, c.position);
        pushToast(
          translations[langRef.current].handoffFrom.replace('{device}', () => c.from),
          'info'
        );
        break;
      }
      case 'addTrack':
        insertTrack(asTrack(c.track), false);
        break;
      case 'playNextTrack':
        insertTrack(asTrack(c.track), true);
        break;
      case 'search':
        searchMusic(c.query, langRef.current)
          .then((sections) => {
            const seen = new Set<string>();
            const items: RemoteTrack[] = [];
            for (const sec of sections)
              for (const x of sec.items) {
                if (items.length >= 30) break;
                const playable = x.type === 'track' || /^[\w-]{11}$/.test(x.id);
                if (!playable || seen.has(x.id)) continue;
                seen.add(x.id);
                items.push({
                  id: x.id,
                  title: x.title,
                  artist: x.artist,
                  cover: x.coverSmall || x.cover || '',
                });
              }
            pushRemoteMessage({ type: 'search', req: c.req, items });
          })
          .catch(() => pushRemoteMessage({ type: 'search', req: c.req, items: [] }));
        break;
    }
  };
  const remoteCommandRef = useLatest(remoteCommand);
  useEffect(() => {
    // komenda pilota odłożona na czas budzenia okna przychodzi jako tekst JSON
    const un = listen<RemoteCommand | string>('zenith-api-cmd', (e) =>
      remoteCommandRef.current(typeof e.payload === 'string' ? JSON.parse(e.payload) : e.payload)
    );
    return () => void un.then((f) => f());
  }, [remoteCommandRef]);
  useEffect(() => {
    if (!remoteEnabled) return;
    registerRemotePusher(() => remoteSnapRef.current());
    let cancelled = false;
    startRemote((c) => remoteCommandRef.current(c))
      .then(() => {
        if (!cancelled) remoteSnapRef.current();
      })
      .catch((e) => {
        const tr = translations[langRef.current];
        pushToast(`${tr.remoteError}: ${errorText(tr, e)}`, 'error');
      });
    return () => {
      cancelled = true;
      registerRemotePusher(null);
      void stopRemote();
    };
  }, [remoteEnabled, remoteCommandRef, remoteSnapRef, langRef]);
}
