import { useCallback, useEffect, useRef } from 'react';
import { useLatest } from '../hooks/useLatest';
import { mixIn, shuffleUpcoming, unshuffle, wantsMix } from '../utils/queue';
import { smartShuffle } from '../utils/smartShuffle';
import type { AutoplayRadio } from './useAutoplayRadio';
import type { CastState } from './useCastState';
import type { PlayerState } from './usePlayerState';

interface QueueModesDeps {
  player: PlayerState;
  castState: CastState;
  autoplay: AutoplayRadio;
}

export function useQueueModes({ player, castState, autoplay }: QueueModesDeps) {
  const { castActiveRef, castSetMuted, castStatusRef } = castState;
  const {
    setIsMuted,
    audio,
    setLoopMode,
    queue,
    shuffleOn,
    originalQueueRef,
    setQueue,
    queueIndex,
    setQueueIndex,
    setShuffleOn,
    playHistoryRef,
    setMixOn,
    mixOn,
    queueRef,
    queueIndexRef,
    mixOnRef,
  } = player;
  const { similarTo } = autoplay;

  const toggleMute = useCallback(() => {
    if (castActiveRef.current) {
      castSetMuted(!castStatusRef.current?.muted);
      return;
    }
    setIsMuted((m) => {
      audio.muted = !m;
      return !m;
    });
  }, [castActiveRef, setIsMuted, castSetMuted, castStatusRef, audio]);

  const cycleLoop = useCallback(() => {
    setLoopMode((m) => (m === 'off' ? 'all' : m === 'all' ? 'one' : 'off'));
  }, [setLoopMode]);

  const toggleShuffle = useCallback(() => {
    if (queue.length === 0) return;
    if (!shuffleOn) {
      originalQueueRef.current = queue;
      setQueue(shuffleUpcoming(queue, queueIndex, smartShuffle));
      setQueueIndex(0);
      setShuffleOn(true);
    } else {
      const original = originalQueueRef.current;
      if (original && original.length > 0) {
        const back = unshuffle(queue, queueIndex, original);
        setQueue(back.queue);
        setQueueIndex(back.index);
      }
      originalQueueRef.current = null;
      playHistoryRef.current = [];
      setShuffleOn(false);
    }
  }, [
    originalQueueRef,
    playHistoryRef,
    queue,
    queueIndex,
    setQueue,
    setQueueIndex,
    setShuffleOn,
    shuffleOn,
  ]);
  const toggleShuffleRef = useLatest(toggleShuffle);

  useEffect(() => {
    if (!shuffleOn) setMixOn(false);
  }, [setMixOn, shuffleOn]);
  // pięć propozycji na raz: następne dobiera utwór, który gra, gdy te się skończą
  const mixedForRef = useRef('');
  useEffect(() => {
    const cur = queue[queueIndex];
    if (!mixOn) mixedForRef.current = '';
    if (!mixOn || !cur || mixedForRef.current === cur.id || !wantsMix(queue, queueIndex)) return;
    mixedForRef.current = cur.id;
    void similarTo(cur, queue).then((picks) => {
      const latest = queueRef.current;
      const at = queueIndexRef.current;
      if (!mixOnRef.current || !latest.some((t) => t.id === cur.id)) return;
      const fresh = picks.filter((t) => !latest.some((x) => x.id === t.id)).slice(0, 5);
      const next = mixIn(latest, at, fresh);
      queueRef.current = next;
      setQueue(next);
    });
  }, [mixOn, mixOnRef, queue, queueIndex, queueRef, queueIndexRef, similarTo, setQueue]);

  return { toggleMute, cycleLoop, toggleShuffle, toggleShuffleRef };
}

export type QueueModes = ReturnType<typeof useQueueModes>;
