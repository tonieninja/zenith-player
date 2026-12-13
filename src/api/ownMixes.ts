import { invoke } from '@tauri-apps/api/core';
import { translations, type Language } from '../i18n';
import { trackCover } from '../utils/covers';
import type { OwnPlays } from '../utils/ownPlays';
import { smartShuffle } from '../utils/smartShuffle';
import { toTrack, type LibTrack } from './library';
import { interleave } from './localRecs';
import { getArtistPage } from './ytm/artist';
import { loadPlaylistItems } from './ytm/playlist';
import type { Section, Track } from './ytm/types';

const KINDS = ['day', 'repeat', 'forgotten', 'year'] as const;
type OwnMixes = Record<(typeof KINDS)[number], LibTrack[]> & { part: number };

const readMixes = () => invoke<OwnMixes>('own_mixes');

/** Półka miksów z samej historii tego komputera; pusta, dopóki historia jest za krótka. */
export async function ownMixShelf(lang: Language, now = new Date()): Promise<Section[]> {
  const t = translations[lang];
  const mixes = await readMixes();
  const weekday = now.toLocaleDateString(lang, { weekday: 'long' });
  const part = [t.mixMorning, t.mixAfternoon, t.mixEvening, t.mixNight][mixes.part];
  const lastYear = new Date(now.getFullYear() - 1, now.getMonth(), 1);
  const text = {
    day: [t.mixDay, `${weekday}, ${part}`],
    repeat: [t.mixRepeat, t.mixRepeatAbout],
    forgotten: [t.mixForgotten, t.mixForgottenAbout],
    year: [t.mixYear, lastYear.toLocaleDateString(lang, { month: 'long', year: 'numeric' })],
  };
  const covers = new Set<string>();
  const items = KINDS.filter((k) => mixes[k].length).map((k): Track => {
    // ten sam przebój bywa pierwszy w kilku miksach, a kafelki mają się różnić
    const list = mixes[k].map(
      (x) => trackCover(toTrack(x)) || `https://i.ytimg.com/vi/${x.id}/hq720.jpg`
    );
    const coverLarge = list.find((c) => !covers.has(c)) ?? list[0];
    covers.add(coverLarge);
    const [title, artist] = text[k];
    // `cover` z miniaturą filmu zrobiłoby z kafelka szeroki kadr, a to zwykła kwadratowa okładka
    return { id: `mix:${k}`, type: 'playlist', title, artist, cover: '', coverLarge };
  });
  return items.length ? [{ id: 'own-mixes', title: t.ownMixes, items }] : [];
}

export const MAX_SEEDS = 8;
const RADIO_SONGS = 50;
// udział wybranych wykonawców i ile utworów może mieć każdy inny
const VARIETY = [
  { seeds: 0.75, others: 4 },
  { seeds: 0.4, others: 2 },
  { seeds: 0.15, others: 1 },
];

/** `known`: 0 znane, 1 po trochu, 2 tylko nowe; `varied`: od 0 (wybrani wykonawcy) do 2 (wielu różnych). */
export const artistRadioId = (seeds: string[], known: number, varied: number) =>
  `mix:radio:${known}${varied}:${seeds.join()}`;

export function pickRadio(
  own: Track[][],
  similar: Track[][],
  known: number,
  varied: number,
  heard: (t: Track) => boolean
): Track[] {
  const { seeds, others } = VARIETY[varied];
  const mine = interleave(own, Infinity).filter((t) => known < 2 || !heard(t));
  const perArtist = new Map<string, number>();
  const rest = interleave(similar, Infinity).filter((t) => {
    if (known !== 1 && heard(t) !== (known === 0)) return false;
    const who = t.artistId || t.artist;
    const n = perArtist.get(who) ?? 0;
    perArtist.set(who, n + 1);
    return n < others;
  });
  const out: Track[] = [];
  let used = 0;
  while (out.length < RADIO_SONGS && (mine.length || rest.length)) {
    const seedTurn = used < (out.length + 1) * seeds;
    const next = (seedTurn ? mine.shift() : rest.shift()) ?? mine.shift() ?? rest.shift()!;
    if (next && own.some((l) => l.includes(next))) used += 1;
    out.push(next);
  }
  return out;
}

async function artistRadio(id: string, lang: Language): Promise<Track[]> {
  const [, , tune, list] = id.split(':');
  const seeds = list.split(',');
  const load = (from: string | null | undefined) =>
    from ? loadPlaylistItems(from, lang, undefined, () => true).then((r) => r.items) : [];
  const lists = await Promise.all(
    seeds.map(async (seed) => {
      const { header } = await getArtistPage(seed, lang).catch(() => ({ header: null }));
      return Promise.all([load(header?.songsId), load(header?.radioId)]);
    })
  );
  const bySeed = (t: Track) => !!t.artistId && seeds.includes(t.artistId);
  const songs = (l: Track[]) => l.filter((t) => t.type === 'track');
  const own = lists.map(([top, radio]) =>
    smartShuffle([...songs(top).slice(0, 60), ...songs(radio).filter(bySeed)])
  );
  const similar = lists.map(([, radio]) => smartShuffle(songs(radio).filter((t) => !bySeed(t))));
  const all = [...own, ...similar].flat().map(({ id, title, artist }) => ({ id, title, artist }));
  const plays = await invoke<OwnPlays[]>('db_own_plays', { songs: all }).catch(() => []);
  const heard = new Set(all.filter((_, i) => plays[i]?.plays).map((t) => t.id));
  return pickRadio(own, similar, Number(tune[0]), Number(tune[1]), (t) => heard.has(t.id));
}

/** Utwory listy `mix:…`, której YouTube Music nie zna. */
export async function ownMixTracks(id: string, lang: Language): Promise<Track[]> {
  if (id.startsWith('mix:radio:')) return artistRadio(id, lang);
  const mixes = await readMixes();
  const kind = KINDS.find((k) => id === `mix:${k}`);
  return kind ? mixes[kind].map(toTrack) : [];
}
