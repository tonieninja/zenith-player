import { useCallback, useEffect, useMemo, useState } from 'react';
import { pluginManager } from '../plugins';

export function usePluginStates() {
  const [pluginStates, setPluginStates] = useState<Record<string, boolean>>(() =>
    pluginManager.getStates()
  );
  const togglePlugin = useCallback((id: string) => {
    pluginManager.toggle(id);
    setPluginStates(pluginManager.getStates());
  }, []);

  useEffect(() => pluginManager.subscribe((states) => setPluginStates(states)), []);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const pluginChoices = useMemo(() => pluginManager.getChoices(), [pluginStates]);

  const [discordClientId, setDiscordClientId] = useState(
    () => localStorage.getItem('zenith_discord_client_id') || ''
  );
  const saveDiscordClientId = useCallback((value: string) => {
    setDiscordClientId(value);
    if (value.trim()) localStorage.setItem('zenith_discord_client_id', value.trim());
    else localStorage.removeItem('zenith_discord_client_id');
  }, []);

  return { pluginStates, togglePlugin, pluginChoices, discordClientId, saveDiscordClientId };
}

export type PluginStatesBag = ReturnType<typeof usePluginStates>;
