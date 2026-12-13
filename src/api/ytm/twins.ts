import type { Language } from '../../i18n';
import { searchFilterPage, searchSongsStrict, VIDEOS_PARAMS } from './search';
import type { Track } from './types';

const VIDEO_NOISE =
  /\b(official|music|lyrics?|video|audio|visuali[sz]er|hd|hq|4k|explicit|uncensored|fixed|english|cc|mv)\b/gi;
const letters = (s: string) =>
  s
    .normalize('NFKD')
    .replace(/[^\p{L}\p{N}]/gu, '')
    .toLowerCase();

// wrzutka fana ma w tytule „Wykonawca - Utwór (Official Video)”, a ta sama piosenka w YouTube Music tylko „Utwór”
export function songOfVideo(title: string, uploader: string): { song: string; artist: string }[] {
  const parts = title
    .replace(/\([^)]*\)|\[[^\]]*\]|【[^】]*】/g, ' ')
    .replace(/["'“”‘’`]+/g, ' ')
    .split(/\s[-–—|]\s/)
    .map((s) => s.replace(VIDEO_NOISE, ' ').replace(/\s+/g, ' ').trim())
    .filter(Boolean);
  if (parts.length >= 2) {
    return [
      { artist: parts[0], song: parts[1] },
      { artist: parts[1], song: parts[0] },
    ];
  }
  return [{ artist: uploader.replace(/\s*-\s*Topic$|VEVO$/i, '').trim(), song: parts[0] ?? title }];
}

function sameSong(track: Track, found: Track[]): Track[] {
  const wants = songOfVideo(track.title, track.artist).map((w) => ({
    s: letters(w.song),
    a: letters(w.artist),
  }));
  return found.filter((f) => {
    const t = letters(f.title);
    const fa = letters(f.artist);
    return (
      f.id !== track.id &&
      wants.some(
        ({ s, a }) =>
          (t === s || (s.length >= 3 && t.startsWith(s)) || (t.length >= 3 && s.startsWith(t))) &&
          (!a || fa.includes(a) || (fa.length >= 3 && a.includes(fa)))
      )
    );
  });
}

export const pickSongTwins = (track: Track, found: Track[]): string[] =>
  sameSong(track, found)
    .map((f) => f.id)
    .slice(0, 3);

export async function findSongTwins(track: Track, lang: Language): Promise<string[]> {
  const [w] = songOfVideo(track.title, track.artist);
  try {
    return pickSongTwins(track, await searchSongsStrict(`${w.song} ${w.artist}`, lang));
  } catch {
    return [];
  }
}

// koncert, cover albo sam napis z tekstem to nie teledysk tej piosenki
const OTHER_TAKE =
  /\b(live|lyrics?|karaoke|cover|remix|acoustic|instrumental|slowed|sped|nightcore|reaction|teaser|trailer|audio|na żywo|akustycz\w*|en vivo|ao vivo|en directo|dal vivo|unplugged)\b/i;

export function pickVideoTwin(song: Track, found: Track[]): Track | undefined {
  const twins = sameSong(song, found).filter(
    (f) => !OTHER_TAKE.test(f.title) || OTHER_TAKE.test(song.title)
  );
  return twins.find((f) => letters(f.title) === letters(song.title)) ?? twins[0];
}

/** Teledysk piosenki, która sama ma tylko okładkę; gość nie dostaje od YouTube pary piosenka–teledysk. */
export async function findVideoTwin(song: Track, lang: Language): Promise<Track | undefined> {
  const [w] = songOfVideo(song.title, song.artist);
  const { items } = await searchFilterPage(`${w.song} ${w.artist}`, VIDEOS_PARAMS, lang);
  return pickVideoTwin(
    song,
    items.filter((i) => i.type === 'track')
  );
}

/** Inne nagrania zablokowanego utworu: najpierw piosenka, potem teledysk, bo mają osobne licencje i blokady. */
export async function findOtherVersions(track: Track, lang: Language): Promise<string[]> {
  const [songs, video] = await Promise.all([
    findSongTwins(track, lang),
    findVideoTwin(track, lang).catch(() => undefined),
  ]);
  const ids = [songs[0], video?.id, ...songs.slice(1)];
  return [...new Set(ids.filter((id) => id !== undefined))];
}
