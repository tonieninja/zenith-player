import { Channel, invoke } from '@tauri-apps/api/core';
import type { LyricsProvider, LyricsResult, Track } from '../api/youtube';
import { lyricsFix } from './fixes';
import { isEpisode } from '../utils/episodes';
import { getLyricsPrefs, lyricsUpgrade } from './prefs';

// tokeny i sekret Musixmatch trzyma teraz backend w zaszyfrowanym pliku, kopie z localStorage są zbędne
for (const key of [
  'zenith_mxm_tokens',
  'zenith_mxm_client',
  'zenith_mxm_secret',
  'zenith_mxm_web_down',
  'zenith_mxm_usertoken',
  'zenith_mxm_cooldown',
]) {
  localStorage.removeItem(key);
}

export type LyricsTrack = Pick<Track, 'id' | 'title' | 'artist' | 'durationSec' | 'show'>;

export function getLyrics(
  track: LyricsTrack,
  lang: string,
  preferred?: LyricsProvider,
  onUpdate?: (res: LyricsResult) => void
): Promise<LyricsResult | null> {
  // po tytule odcinka źródła znalazłyby co najwyżej przypadkową piosenkę
  if (isEpisode(track)) return Promise.resolve({ provider: 'Auto', text: null });
  const channel = new Channel<LyricsResult>();
  if (onUpdate) channel.onmessage = onUpdate;
  const fix = lyricsFix(track.id);
  return invoke<LyricsResult>('lyrics_get', {
    track: {
      id: track.id,
      title: fix.title ?? track.title,
      artist: fix.artist ?? track.artist,
      durationSec: track.durationSec,
    },
    lang,
    preferred: preferred ?? 'Auto',
    prefs: getLyricsPrefs(),
    smart: localStorage.getItem('zenith_smart_lyrics') !== '0',
    upgrade: lyricsUpgrade.get(),
    listen: Boolean(onUpdate),
    onUpdate: channel,
  });
}

/** Wynik, po którym warto zapytać ponownie: błąd wywołania albo żadne źródło nie odpowiedziało. */
export const lyricsUnreachable = (res: LyricsResult | null | undefined): boolean =>
  !res || Boolean(res.unreachable);

const RETRY_MS = 15_000;
const RETRY_TRIES = 40;

/** Pyta ponownie co 15 s przez 10 minut i od razu po powrocie sieci, aż któreś źródło odpowie; zwraca zatrzymanie. */
export function retryUnreachable(
  ask: () => Promise<LyricsResult | null>,
  onAnswer: (res: LyricsResult) => void
): () => void {
  let stopped = false;
  let busy = false;
  let tries = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const later = () => {
    if (!stopped) timer = setTimeout(attempt, RETRY_MS);
  };
  const stop = () => {
    stopped = true;
    clearTimeout(timer);
    window.removeEventListener('online', attempt);
  };
  function attempt() {
    if (stopped || busy) return;
    clearTimeout(timer);
    if (++tries > RETRY_TRIES) return stop();
    if (!navigator.onLine) return later();
    busy = true;
    ask().then(
      (res) => {
        busy = false;
        if (stopped) return;
        if (!res || lyricsUnreachable(res)) return later();
        stop();
        onAnswer(res);
      },
      () => {
        busy = false;
        later();
      }
    );
  }
  window.addEventListener('online', attempt);
  later();
  return stop;
}

export const clearLyricsCache = (): Promise<unknown> =>
  Promise.resolve()
    .then(() => invoke('lyrics_clear_cache'))
    .catch(() => undefined);
