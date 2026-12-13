import { useEffect } from 'react';
import { setNowPlaying } from '../utils/nowPlaying';
import { formatTime } from '../utils/playback';
import { useKeepAwake } from './useKeepAwake';
import { useListeningRoom } from './useListeningRoom';
import { useLyricsSync } from './useLyricsSync';
import { useNativePlan } from './useNativePlan';
import { usePresence } from './usePresence';
import { useRemoteBridge } from './useRemoteBridge';
import { useSessionSave } from './useSessionSave';
import type { Transport } from './useTransport';

type Deps<Hook extends (deps: never) => unknown> = Parameters<Hook>[0];

type PlaybackEffectsProps = Deps<typeof useKeepAwake> &
  Deps<typeof useNativePlan> &
  Deps<typeof usePresence> &
  Omit<Deps<typeof useSessionSave>, 'nativePlan'> &
  Deps<typeof useRemoteBridge> &
  Deps<typeof useListeningRoom> &
  Deps<typeof useLyricsSync> & { transport: Transport };

/** Skutki pauzy i zmiany długości utworu. Osobny komponent bez widoku, żeby nie renderowały całego App. */
export function PlaybackEffects(props: PlaybackEffectsProps) {
  const { player, progressUi, transport } = props;
  const { currentTrack, progressRef, isPlayingRef, durationRef } = player;
  const { togglePlay } = transport;
  const isPlaying = player.playing.useValue();
  const duration = player.duration.useValue();
  // dopiero przy renderze: silnik po błędzie sam się pauzuje, a obsługa błędu pyta o stan sprzed pauzy
  isPlayingRef.current = isPlaying;
  durationRef.current = duration;

  useKeepAwake(props);
  useEffect(() => {
    setNowPlaying(currentTrack?.id ?? null, isPlaying, () => void togglePlay());
  }, [currentTrack?.id, isPlaying, togglePlay]);
  const nativePlan = useNativePlan(props);
  usePresence(props);
  useSessionSave({ ...props, nativePlan });
  useRemoteBridge(props);
  useListeningRoom(props);

  const { progressTimeElRef, durationTimeElRef, showRemaining } = progressUi;
  useEffect(() => {
    progressTimeElRef.current?.replaceChildren(
      document.createTextNode(formatTime(progressRef.current))
    );
    const label =
      showRemaining && duration > 0
        ? `-${formatTime(Math.max(0, duration - progressRef.current))}`
        : formatTime(duration);
    durationTimeElRef.current?.replaceChildren(document.createTextNode(label));
  }, [duration, progressRef, showRemaining, durationTimeElRef, progressTimeElRef]);
  useLyricsSync(props);
  return null;
}
