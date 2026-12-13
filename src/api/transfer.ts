import { useSyncExternalStore } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { pushToast } from '../components/Toast';
import { currentLang, errorText, translations, type Language } from '../i18n';
import { FAVORITES_MAX, readSavedTracks } from '../utils/favorites';
import { addToCollection, saveCollection } from './library';
import { addMissingTracks, addTracks } from './playlistManager';
import { findOnYoutube, type SpotifyTrack } from './spotify';
import {
  createPlaylist,
  isLoggedIn,
  loadPlaylistItems,
  searchFilterPage,
  searchSongsStrict,
  SessionExpiredError,
  setTrackRating,
  VIDEOS_PARAMS,
} from './youtube';
import type { Track } from './ytm/types';

export interface SourceList {
  name: string;
  /** Polubione utwory, od najnowszego. */
  liked?: boolean;
  tracks: SpotifyTrack[];
}

interface Song extends SpotifyTrack {
  /** Utwór w YouTube Music; null, gdy żaden nie jest pewny, a bez pola jeszcze go nie szukano. */
  hit?: Track | null;
  /** Podobne utwory do wyboru, gdy żaden nie był pewny. */
  options?: Track[];
}

interface TransferList {
  name: string;
  liked: boolean;
  songs: number[];
  /** Id założonej playlisty albo „lib:5” dla kolekcji na tym komputerze. */
  target?: string;
  /** Ile utworów już zapisano. */
  saved?: number;
  /** Ilu polubień YouTube Music nie przyjęło. */
  failed?: number;
}

export interface Transfer {
  /** Opis nowych playlist, np. „Zaimportowano z Deezera”. */
  about: string;
  note?: string;
  lists: TransferList[];
  /** Każdy utwór raz, choćby był na wielu listach. */
  songs: Song[];
  phase: 'matching' | 'review' | 'saving' | 'done';
}

interface State {
  job: Transfer | null;
  running: boolean;
  error: unknown;
}

// więcej YouTube Music nie mieści w jednej playliście
const LIST_MAX = 5000;
const SAVE_EVERY = 25;
const REMINDED = 'zenith_transfer_reminded';
/** Polubione trafiły na konto albo do ulubionych; w `detail` są te, które ma dopisać okno. */
export const TRANSFER_SAVED = 'zenith-transfer-saved';
export const TRANSFER_OPEN = 'zenith-transfer-open';

let state: State = { job: null, running: false, error: null };
const listeners = new Set<() => void>();
const emit = (next: Partial<State> = {}) => {
  state = { ...state, ...next };
  listeners.forEach((l) => l());
};
export const subscribeTransfer = (cb: () => void) => {
  listeners.add(cb);
  return () => void listeners.delete(cb);
};
export const getTransfer = () => state;
export const useTransfer = () => useSyncExternalStore(subscribeTransfer, getTransfer);

// otwarte okno samo pokazuje postęp i błędy, więc powiadomienie jest tylko dla zamkniętego
let watched = 0;
export const watchTransfer = () => {
  watched += 1;
  return () => void (watched -= 1);
};
const tell = (text: string, tone: 'success' | 'info' | 'error') =>
  watched ||
  pushToast(text, tone, 12_000, {
    label: translations[currentLang()].moveOpen,
    onClick: () => window.dispatchEvent(new Event(TRANSFER_OPEN)),
  });

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

let writes: Promise<unknown> = Promise.resolve();
function persist() {
  const body = state.job && state.job.phase !== 'done' ? JSON.stringify(state.job) : null;
  writes = writes.then(() => invoke('transfer_save', { body })).catch(() => undefined);
  return writes;
}

/** Niedokończone przenoszenie z dysku, np. po zamknięciu programu. */
export async function loadTransfer() {
  if (state.job) return;
  const raw = await invoke<string | null>('transfer_load').catch(() => null);
  try {
    const job = JSON.parse(raw || 'null') as Transfer | null;
    if (!state.job && Array.isArray(job?.songs) && Array.isArray(job.lists)) emit({ job });
  } catch {
    /* ucięty plik: przenoszenie zaczyna się od nowa */
  }
}

/** Po starcie programu przypomina o przenoszeniu, które przerwano w połowie, najwyżej raz dziennie. */
export async function remindTransfer() {
  const today = new Date().toDateString();
  await loadTransfer();
  if (!state.job || state.running || localStorage.getItem(REMINDED) === today) return;
  localStorage.setItem(REMINDED, today);
  tell(translations[currentLang()].moveUnfinished, 'info');
}

export function startTransfer(lists: SourceList[], about: string, note?: string) {
  const at = new Map<string, number>();
  const songs: Song[] = [];
  const indexOf = ({ title, artist, durationSec }: SpotifyTrack) => {
    const key = `${title}|${artist}`.toLowerCase();
    if (!at.has(key)) at.set(key, songs.push({ title, artist, durationSec }) - 1);
    return at.get(key)!;
  };
  const parts = lists.flatMap((l) => {
    const all = [...new Set(l.tracks.map(indexOf))];
    const size = l.liked ? Infinity : LIST_MAX;
    return Array.from({ length: Math.ceil(all.length / size) || 1 }, (_, n) => ({
      name: n ? `${l.name} (${n + 1})` : l.name,
      liked: !!l.liked,
      songs: l.liked ? all : all.slice(n * size, (n + 1) * size),
    }));
  });
  emit({ job: { about, note, lists: parts, songs, phase: 'matching' }, error: null });
  return runTransfer();
}

let run = 0;
let current: Promise<unknown> = Promise.resolve();

export function pauseTransfer() {
  run += 1;
  emit({ running: false });
  return persist();
}

export function dropTransfer() {
  run += 1;
  emit({ job: null, running: false, error: null });
  return persist();
}

/** Wybór z listy podobnych; null pomija utwór. */
export function chooseMatch(song: Song, hit: Track | null) {
  song.hit = hit;
  emit();
  return persist();
}

/** Najbardziej podobny utwór wszędzie tam, gdzie nic nie wybrano. */
export function takeFirst() {
  for (const s of state.job?.songs ?? []) s.hit ??= s.options?.[0] ?? null;
  emit();
  return persist();
}

/** Po sprawdzeniu niepewnych utworów zapisuje listy. */
export function finishReview() {
  if (state.job) state.job.phase = 'saving';
  return runTransfer();
}

// tyle wystarczy, żeby pokazać, zagrać i zapisać utwór, a plik postępu zostaje mały
const slim = (t: Track): Track => ({
  id: t.id,
  type: 'track',
  title: t.title,
  artist: t.artist,
  cover: t.cover,
  album: t.album,
  durationSec: t.durationSec,
});

async function match(job: Transfer, lang: Language, live: () => boolean) {
  let fresh = 0;
  for (const song of job.songs) {
    if (song.hit !== undefined) continue;
    // setki wyszukiwań bez przerwy kończą się limitem 429
    if (fresh) await wait(300);
    if (!live()) return;
    const { sure, options } = await findOnYoutube(
      song,
      (q) => searchSongsStrict(q, lang),
      (q) => searchFilterPage(q, VIDEOS_PARAMS, lang).then((r) => r.items)
    );
    song.hit = sure && slim(sure);
    if (!sure && options.length) song.options = options.map(slim);
    fresh += 1;
    emit();
    if (fresh % SAVE_EVERY === 0) void persist();
  }
  job.phase = job.songs.some((s) => s.options) ? 'review' : 'saving';
}

export const songsOf = (job: Transfer, list: TransferList) => [
  ...new Map(list.songs.flatMap((i) => job.songs[i].hit ?? []).map((t) => [t.id, t])).values(),
];

const rated = (t: Track) =>
  invoke('db_rate', { videoId: t.id, rating: 1, title: t.title, artist: t.artist }).catch(
    () => undefined
  );

async function like(list: TransferList, tracks: Track[], lang: Language, live: () => boolean) {
  // YouTube układa polubione po czasie kliknięcia, więc najstarszy idzie pierwszy
  const order = [...tracks].reverse();
  let row = 0;
  for (let i = list.saved ?? 0; i < order.length; i += 1) {
    if (!live()) return;
    try {
      await setTrackRating(order[i].id, 'LIKE', lang);
      void rated(order[i]);
      row = 0;
    } catch (e) {
      // jeden usunięty utwór nie zatrzymuje reszty, ale kilka z rzędu to już brak sieci albo limit
      list.failed = (list.failed ?? 0) + 1;
      row += 1;
      if (row === 3 || e instanceof SessionExpiredError) {
        list.failed -= row;
        list.saved = i + 1 - row;
        throw e;
      }
      await wait(2000);
    }
    list.saved = i + 1;
    emit();
    if (list.saved % SAVE_EVERY === 0) void persist();
    await wait(250);
  }
  // YouTube Music potrafi potwierdzić polubienie i go nie zapisać
  const { items } = await loadPlaylistItems('VLLM', lang);
  const have = new Set(items.map((t) => t.id));
  const lost = tracks.slice(0, items.length).filter((t) => !have.has(t.id));
  for (const t of lost.reverse()) {
    if (!live()) return;
    await setTrackRating(t.id, 'LIKE', lang).catch(() => undefined);
    await wait(250);
  }
}

async function save(job: Transfer, lang: Language, live: () => boolean) {
  const authed = await isLoggedIn();
  const favorites = readSavedTracks(localStorage.getItem('zenith_saved_tracks')).length;
  for (const list of job.lists) {
    const tracks = songsOf(job, list);
    if (!live()) return;
    if (!tracks.length || list.saved === tracks.length) continue;
    let local: Track[] = [];
    if (list.liked && authed) await like(list, tracks, lang, live);
    else if (list.liked && favorites + tracks.length <= FAVORITES_MAX) {
      local = tracks;
      await Promise.all(tracks.map(rated));
    } else if (authed && !list.target?.startsWith('lib:')) {
      const ids = tracks.map((t) => t.id);
      if (list.target) await addMissingTracks(list.target, ids, lang);
      else {
        const id = await createPlaylist(list.name.slice(0, 150), job.about, 'PRIVATE', lang);
        if (!id) throw new Error('no playlist id');
        list.target = id;
        await persist();
        await addTracks(id, ids, lang);
      }
    } else {
      const id = Number(list.target?.slice(4)) || (await saveCollection(null, list.name));
      list.target = `lib:${id}`;
      await persist();
      await addToCollection(id, tracks);
    }
    if (!live()) return;
    list.saved = tracks.length;
    emit();
    void persist();
    window.dispatchEvent(new CustomEvent<Track[]>(TRANSFER_SAVED, { detail: local }));
  }
  job.phase = 'done';
}

/** Zaczyna albo wznawia od miejsca, w którym przerwano. */
export function runTransfer() {
  const mine = (run += 1);
  const live = () => run === mine;
  emit({ running: true, error: null });
  // poprzedni przebieg kończy jeszcze jedno zapytanie; drugi obok niego założyłby tę samą playlistę dwa razy
  current = current.then(async () => {
    const { job } = state;
    if (!job || !live()) return;
    const lang = currentLang();
    const t = translations[lang];
    try {
      await persist();
      if (job.phase === 'matching') await match(job, lang, live);
      if (job.phase === 'saving' && live()) await save(job, lang, live);
      if (!live()) return;
      if (job.phase === 'review') tell(t.moveReviewReady, 'info');
      if (job.phase === 'done') tell(t.moveDoneToast, 'success');
    } catch (error) {
      if (!live()) return;
      emit({ error });
      tell(
        t.moveFailed.replace('{err}', () => errorText(t, error)),
        'error'
      );
    }
    emit({ running: false });
    await persist();
  });
  return current;
}
