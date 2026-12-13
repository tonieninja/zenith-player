import { useEffect } from 'react';
import { pluginManager } from '../plugins';
import { startDuckMonitor, stopDuckMonitor } from '../plugins/duckOnVoice';
import type { PlayerState } from './usePlayerState';
import type { PluginStatesBag } from './usePluginStates';

interface DuckOnVoiceDeps {
  player: PlayerState;
  plugins: PluginStatesBag;
}

export function useDuckOnVoice({ player, plugins }: DuckOnVoiceDeps) {
  const { volumeRef, audio } = player;
  const { pluginStates } = plugins;

  useEffect(() => {
    if (!pluginManager.isEnabled('duck-on-voice')) {
      stopDuckMonitor();
      return;
    }
    startDuckMonitor(
      () => volumeRef.current,
      (v) => {
        audio.volume = v;
      }
    );
    return () => stopDuckMonitor();
  }, [audio, pluginStates, volumeRef]);
}
