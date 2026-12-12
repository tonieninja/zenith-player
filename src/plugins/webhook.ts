import { invoke } from '@tauri-apps/api/core';
import { NowPlayingInfo, ZenithPlugin } from './types';

export const WEBHOOK_URL_KEY = 'zenith_webhook_url';

export function getWebhookUrl(): string {
  return localStorage.getItem(WEBHOOK_URL_KEY) || '';
}

export function setWebhookUrl(url: string) {
  if (url.trim()) localStorage.setItem(WEBHOOK_URL_KEY, url.trim());
  else localStorage.removeItem(WEBHOOK_URL_KEY);
}

async function postWebhook(info: NowPlayingInfo) {
  const url = getWebhookUrl();
  if (!url) return;
  // adres sprawdza Rust, ten sam dla okna i dla grania z zasobnika
  await invoke<number>('post_webhook', {
    url,
    body: JSON.stringify({
      event: 'track_change',
      title: info.title,
      artist: info.artist,
      id: info.id,
      position: info.position,
      duration: info.duration,
      isPlaying: info.isPlaying,
      // adres okładki z dysku ma w sobie klucz do lokalnego serwera
      coverUrl: info.coverUrl?.startsWith('https') ? info.coverUrl : undefined,
      timestamp: Date.now(),
    }),
  });
}

// utwór, który Rust już zgłosił, gdy okna nie było; odbudowane okno nie wysyła go drugi raz
let sentById: string | null = null;
export function markWebhookSent(id: string | null) {
  sentById = id;
}

export const webhookPlugin: ZenithPlugin = {
  id: 'webhook',
  name: 'Webhook / Stream Deck',
  description:
    'POST JSON to a URL on every track change - works with Stream Deck, Home Assistant, n8n.',
  defaultEnabled: false,
  async onTrackChange(info) {
    const dup = info?.id === sentById;
    sentById = null;
    if (info && !dup) await postWebhook(info);
  },
};
