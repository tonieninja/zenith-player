import { useLatest } from '../hooks/useLatest';
import type { PlayItems } from './usePlayItems';
import type { QueueModes } from './useQueueModes';
import type { Transport } from './useTransport';

interface ControlsDeps {
  playItems: PlayItems;
  transport: Transport;
  modes: QueueModes;
  toggleSave: () => void;
  toggleDislike: () => void;
  seekTo: (time: number) => void;
}

export function useControls({
  playItems,
  transport,
  modes,
  toggleSave,
  toggleDislike,
  seekTo,
}: ControlsDeps) {
  const { togglePlay, playNext, playPrev } = transport;
  const { toggleMute, cycleLoop } = modes;
  const { handleItemClick } = playItems;
  const togglePlayRef = useLatest(togglePlay);
  const playNextRef = useLatest(playNext);
  const playPrevRef = useLatest(playPrev);
  const seekToRef = useLatest(seekTo);
  const toggleMuteRef = useLatest(toggleMute);
  const toggleSaveRef = useLatest(toggleSave);
  const toggleDislikeRef = useLatest(toggleDislike);
  const cycleLoopRef = useLatest(cycleLoop);
  const handleItemClickRef = useLatest(handleItemClick);

  return {
    togglePlayRef,
    playNextRef,
    playPrevRef,
    seekToRef,
    toggleMuteRef,
    toggleSaveRef,
    toggleDislikeRef,
    cycleLoopRef,
    handleItemClickRef,
  };
}

export type Controls = ReturnType<typeof useControls>;
