import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useState } from 'react';

export type RelayPeer = { id: string; name: string };

export type RelayStatus = {
  server: string;
  name: string;
  remoteOn: boolean;
  remoteUrl: string | null;
  remoteQr: string | null;
  groupOn: boolean;
  groupServer: string | null;
  peers: RelayPeer[];
};

export type RelayEvent = {
  kind: 'peers' | 'sent' | 'noanswer' | 'clock';
  device: string;
  minutes?: number;
};

export const relayStatus = () => invoke<RelayStatus>('relay_status');
export const relaySetServer = (server: string) =>
  invoke<RelayStatus>('relay_set_server', { server });
export const relayRemoteSet = (on: boolean) => invoke<RelayStatus>('relay_remote_set', { on });
export const relayRemoteReset = () => invoke<RelayStatus>('relay_remote_reset');
export const relayGroupCode = () => invoke<string>('relay_group_code');
export const relayGroupReset = () => invoke<string>('relay_group_reset');
export const relayGroupJoin = (code: string) => invoke<RelayStatus>('relay_group_join', { code });
export const relayGroupLeave = () => invoke<RelayStatus>('relay_group_leave');
export const handoffSend = (to: string) => invoke<void>('relay_handoff_send', { to });
export const handoffPull = (from: string) => invoke<void>('relay_handoff_pull', { from });

// lista komputerów odświeża się, gdy któryś odpowie na połączenie
export function useRelayStatus(): [RelayStatus | null, (s: RelayStatus) => void] {
  const [status, setStatus] = useState<RelayStatus | null>(null);
  useEffect(() => {
    let alive = true;
    const load = () =>
      void relayStatus()
        .then((s) => {
          if (alive) setStatus(s);
        })
        .catch(() => undefined);
    load();
    const un = listen<RelayEvent>('zenith-relay', (e) => {
      if (e.payload.kind === 'peers') load();
    }).catch(() => null);
    return () => {
      alive = false;
      void un.then((f) => f?.());
    };
  }, []);
  return [status, setStatus];
}
