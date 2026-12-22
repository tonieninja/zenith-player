import { invoke } from '@tauri-apps/api/core';
import { ZenithPlugin } from './types';

export interface RoomState {
  trackId: string;
  title: string;
  artist: string;
  coverUrl?: string;
  position: number;
  isPlaying: boolean;
  hostId: string;
  sentAt?: number;
}

export const ROOM_CODE_KEY = 'zenith_room_code';
export const ROOM_ROLE_KEY = 'zenith_room_role';
export const ROOM_PORT_KEY = 'zenith_room_port';

type Role = 'host' | 'guest' | '';

let onSync: ((state: RoomState) => void) | null = null;
let onStatus: ((msg: string) => void) | null = null;
let guestSocket: WebSocket | null = null;
let leaveGen = 0;

function setRole(role: Role, code: string, port?: number) {
  if (code) localStorage.setItem(ROOM_CODE_KEY, code);
  else localStorage.removeItem(ROOM_CODE_KEY);
  if (role) localStorage.setItem(ROOM_ROLE_KEY, role);
  else localStorage.removeItem(ROOM_ROLE_KEY);
  if (port) localStorage.setItem(ROOM_PORT_KEY, String(port));
  else localStorage.removeItem(ROOM_PORT_KEY);
}

// mniejszej różnicy nie słychać, a każde przewinięcie to przerwa w dźwięku
const ROOM_DRIFT_S = 1.25;

export interface RoomGuest {
  trackId: () => string | null;
  /** Włącza utwór od podanej sekundy; obietnica kończy się, gdy jest załadowany. */
  open: (state: RoomState, at: number) => Promise<unknown>;
  time: () => number;
  seek: (time: number) => void;
  paused: () => boolean;
  setPlaying: (on: boolean) => void;
}

/** Odtwarzacz gościa idzie za gospodarzem; w trakcie ładowania czeka, a potem wyrównuje do ostatniego stanu. */
export function createRoomFollower(guest: RoomGuest): (state: RoomState) => void {
  let last: RoomState;
  let opening: string | null = null;
  const hostTime = (s: RoomState) =>
    s.position + (s.sentAt && s.isPlaying ? Math.max(0, (Date.now() - s.sentAt) / 1000) : 0);
  const align = (s: RoomState) => {
    const at = hostTime(s);
    if (Math.abs(guest.time() - at) > ROOM_DRIFT_S) guest.seek(at);
    if (s.isPlaying === guest.paused()) guest.setPlaying(s.isPlaying);
  };
  return (state) => {
    last = state;
    const id = state.trackId;
    if (opening === id) return;
    if (guest.trackId() === id) {
      align(state);
      return;
    }
    opening = id;
    const at = hostTime(state);
    void guest
      .open(state, at > ROOM_DRIFT_S ? at : 0)
      .catch(() => undefined)
      .then(() => {
        if (opening !== id) return;
        opening = null;
        if (guest.trackId() === id && last.trackId === id) align(last);
      });
  };
}

export function registerRoomSyncHandler(fn: (state: RoomState) => void) {
  onSync = fn;
}

export function unregisterRoomSyncHandler() {
  onSync = null;
}

export function registerRoomStatusHandler(fn: (msg: string) => void) {
  onStatus = fn;
}

export function getRoomCode(): string {
  return localStorage.getItem(ROOM_CODE_KEY) || '';
}

export function isRoomHost(): boolean {
  return localStorage.getItem(ROOM_ROLE_KEY) === 'host';
}

export async function createRoom(): Promise<string> {
  await leaveRoom();
  onStatus?.('connecting');
  try {
    const code = await invoke<string>('room_create');
    const port = await invoke<number>('room_get_port');
    setRole('host', code, port);
    onStatus?.('host-ready');
    return code;
  } catch (e) {
    setRole('', '');
    onStatus?.('error');
    throw e instanceof Error ? e : new Error(String(e));
  }
}

export async function joinRoom(code: string): Promise<boolean> {
  const cleaned = code.trim().toUpperCase();
  if (!/^[A-Z0-9]{6}$/.test(cleaned)) return false;
  await leaveRoom();
  const gen = leaveGen;
  // wyjście albo wyłączenie wtyczki w trakcie dołączania wygrywa; gniazdo należy już do kogoś innego
  const left = () => gen !== leaveGen;
  onStatus?.('connecting');

  try {
    const ok = await invoke<boolean>('room_join', { code: cleaned });
    if (left()) return false;
    if (!ok) {
      onStatus?.('error');
      return false;
    }
    let port = 18765;
    try {
      port = await invoke<number>('room_get_port');
    } catch {
      port = Number(localStorage.getItem(ROOM_PORT_KEY) || 18765);
    }
    if (left()) return false;
    const ws = new WebSocket(`ws://127.0.0.1:${port}/ws?code=${encodeURIComponent(cleaned)}`);
    guestSocket = ws;
    await new Promise<void>((resolve, reject) => {
      const t = window.setTimeout(() => reject(new Error('ws timeout')), 8000);
      ws.onopen = () => {
        window.clearTimeout(t);
        resolve();
      };
      ws.onerror = () => {
        window.clearTimeout(t);
        reject(new Error('ws error'));
      };
    });
    if (left()) {
      ws.close();
      return false;
    }
    ws.onmessage = (ev) => {
      let state: RoomState | null;
      try {
        state = JSON.parse(String(ev.data)) as RoomState;
      } catch {
        return;
      }
      if (state?.trackId != null) onSync?.(state);
    };
    ws.onclose = () => onStatus?.('peer-left');
    setRole('guest', cleaned, port);
    onStatus?.('joined');
    return true;
  } catch {
    if (left()) return false;
    // gniazdo po timeoucie mogłoby się jeszcze otworzyć i wisieć bez właściciela
    dropGuestSocket();
    setRole('', '');
    onStatus?.('error');
    return false;
  }
}

function dropGuestSocket() {
  if (!guestSocket) return;
  // własne wyjście to nie „druga strona wyszła”
  guestSocket.onclose = null;
  guestSocket.close();
  guestSocket = null;
}

export async function leaveRoom() {
  leaveGen += 1;
  dropGuestSocket();
  if (isRoomHost()) await invoke('room_leave');
  setRole('', '');
  onStatus?.('left');
}

export async function broadcastRoom(state: RoomState) {
  if (!isRoomHost()) return;
  const payload = { ...state, sentAt: Date.now() };
  await invoke('room_broadcast', {
    state: {
      trackId: payload.trackId,
      title: payload.title,
      artist: payload.artist,
      coverUrl: payload.coverUrl ?? null,
      position: payload.position,
      isPlaying: payload.isPlaying,
      hostId: payload.hostId,
      sentAt: payload.sentAt,
    },
  });
}

export function roomPeerCount(): number {
  return _peerCache;
}

let _peerCache = 0;

export async function refreshRoomPeerCount(): Promise<number> {
  try {
    _peerCache = await invoke<number>('room_peer_count');
  } catch {
    _peerCache = 0;
  }
  return _peerCache;
}

export const listeningRoomPlugin: ZenithPlugin = {
  id: 'listening-room',
  name: 'Listening room',
  description: 'Listen in sync with friends over the internet: create a room and send them the code.',
  defaultEnabled: false,
  extra: 'integrations',
  async onEnable() {
    // rola z localStorage przeżywa restart, a pokój i gniazdo gościa nie; okno nie zwalniało się w zasobniku
    if (guestSocket || !getRoomCode()) return;
    const live = await invoke<string | null>('room_get_code').catch(() => null);
    if (!live) setRole('', '');
  },
  async onDisable() {
    unregisterRoomSyncHandler();
    await leaveRoom();
  },
};
