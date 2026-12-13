import { invoke } from '@tauri-apps/api/core';
import { currentT } from '../i18n';
import { storedFlag } from '../lyrics/flag';
import { NowPlayingInfo, ZenithPlugin } from './types';
import { isYouTubeVideoId } from '../utils/covers';
import { flushPrefs } from '../utils/prefsMirror';

export const DEFAULT_CLIENT_ID = '1514342633374486709';

const MIN_UPDATE_INTERVAL_MS = 4000;
const RETRY_MS = 15000;
const BUSY_RETRY_MS = 1000;

export function getDiscordClientId(): string {
  const own = localStorage.getItem('zenith_discord_client_id')?.trim() ?? '';
  // niedokończony lub śmieciowy wpis z pola ustawień nie może po cichu wyłączyć statusu
  return /^\d{17,20}$/.test(own) ? own : DEFAULT_CLIENT_ID;
}

// te trzy ustawienia czyta Rust z bazy, więc obowiązują też, gdy kolejka gra bez okna
export const discordOnPause = storedFlag('zenith_discord_paused', () => true);
export const discordButtons = storedFlag('zenith_discord_buttons', () => true);
const LIST_KEY = 'zenith_discord_list';
export const DISCORD_LISTS = ['song', 'artist', 'app'] as const;
export type DiscordList = (typeof DISCORD_LISTS)[number];
export const getDiscordList = () =>
  DISCORD_LISTS.find((l) => l === localStorage.getItem(LIST_KEY)) ?? 'song';
export const setDiscordList = (list: DiscordList) => localStorage.setItem(LIST_KEY, list);

let shown: NowPlayingInfo | null = null;
let lastSentKey = '';
let lastSentAt = 0;
let pendingTimer: ReturnType<typeof setTimeout> | null = null;
let retryTimer: ReturnType<typeof setTimeout> | null = null;

function stopTimers() {
  if (pendingTimer) clearTimeout(pendingTimer);
  if (retryTimer) clearTimeout(retryTimer);
  pendingTimer = null;
  retryTimer = null;
}

/** Zmienione ustawienia mają być widać od razu, a nie od następnego utworu. */
export async function refreshDiscord() {
  await flushPrefs();
  if (!shown) return;
  const passed = shown.isPlaying ? (Date.now() - lastSentAt) / 1000 : 0;
  send({ ...shown, position: shown.position + passed });
}

function send(info: NowPlayingInfo) {
  shown = info;
  lastSentAt = Date.now();
  const sentAt = lastSentAt;
  void invoke('discord_update_presence', {
    payload: {
      clientId: getDiscordClientId(),
      title: info.title,
      artist: info.artist,
      duration: info.duration,
      position: info.position,
      isPlaying: info.isPlaying,
      // okładkę z dysku widzi tylko ten komputer
      coverUrl: info.coverUrl?.startsWith('https') ? info.coverUrl : null,
      trackUrl: isYouTubeVideoId(info.id) ? `https://music.youtube.com/watch?v=${info.id}` : null,
      context: info.context || null,
      album: info.album || null,
      pausedText: currentT().discordPaused,
    },
  }).catch((e: unknown) => {
    lastSentKey = '';
    // Discord włączony po Zenith albo zrestartowany: bez ponowienia status czekałby na następny utwór
    if (sentAt !== lastSentAt || retryTimer) return;
    retryTimer = setTimeout(
      () => {
        retryTimer = null;
        if (sentAt !== lastSentAt) return;
        const shift = info.isPlaying ? (Date.now() - sentAt) / 1000 : 0;
        send({ ...info, position: info.position + shift });
      },
      // „busy” to poprzednia aktualizacja jeszcze w drodze; 15 s zostawiałoby na Discordzie stary stan, np. pauzę
      e === 'busy' ? BUSY_RETRY_MS : RETRY_MS
    );
  });
}

export const discordPresencePlugin: ZenithPlugin = {
  id: 'discord-rpc',
  name: 'Discord Rich Presence',
  description:
    'Shows the currently playing track, artist, cover art and a live progress bar on your Discord profile.',
  defaultEnabled: false,

  onNowPlaying(info: NowPlayingInfo | null) {
    stopTimers();
    if (!info) {
      shown = null;
      lastSentKey = '';
      void invoke('discord_clear_presence');
      return;
    }
    const key = `${info.id}|${info.isPlaying}|${Math.round(info.duration)}|${info.context ?? ''}`;
    const elapsed = Date.now() - lastSentAt;
    if (key !== lastSentKey || elapsed >= MIN_UPDATE_INTERVAL_MS) {
      lastSentKey = key;
      send(info);
    } else {
      const wait = MIN_UPDATE_INTERVAL_MS - elapsed;
      pendingTimer = setTimeout(() => {
        pendingTimer = null;
        lastSentKey = key;
        send({ ...info, position: info.position + wait / 1000 });
      }, wait);
    }
  },

  onDisable() {
    stopTimers();
    shown = null;
    lastSentKey = '';
    lastSentAt = 0;
    void invoke('discord_disconnect');
  },
};
