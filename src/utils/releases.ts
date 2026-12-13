import { useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { getLibrary, guestArtists, subscribeSaved, type Track } from '../api/youtube';
import { translations, type Language } from '../i18n';
import { storedFlag } from '../lyrics/flag';
import { ago } from './ago';
import { isMac } from './auxWindow';
import { loadFolders } from './playlists';

/** Sprawdzaniem w tle i samym powiadomieniem zajmuje się Rust (innertube/releases.rs), także z zasobnika. */
export const releaseNotify = storedFlag('zenith_release_notify');
export const canNotify = () => !isMac();

export type Release = Track & { kind: string; released: number };

/** Oddaje Rustowi obserwowanych wykonawców (subskrypcje i przypiętych) i mówi, ilu ich jest. */
export async function followArtists(lang: Language): Promise<number> {
  const subs = await getLibrary('subscriptions', lang, { whole: true, strict: true });
  const all = [...subs.flatMap((s) => s.items), ...(loadFolders().pins ?? []), ...guestArtists()];
  const artists = new Map(
    all
      .filter((a) => a.type === 'artist' && a.id.startsWith('UC'))
      .map((a) => [a.id, { id: a.id, name: a.title }])
  );
  const t = translations[lang];
  const words = { one: t.releaseBy, many: t.releasesMany };
  await invoke('releases_follow', { artists: [...artists.values()], lang, words });
  return artists.size;
}

export const listReleases = () => invoke<Release[]>('releases_list');
export const checkReleases = () => invoke<void>('releases_check');

/** Karta premiery; rodzaj i dzień stoją osobno od wykonawcy, bo jego nazwa idzie dalej na stronę albumu. */
export const releaseCard = ({ kind, released, ...track }: Release, lang: Language): Track => ({
  ...track,
  note: [kind, ago(released, lang)].filter(Boolean).join(' • '),
});

// start ma ważniejsze zapytania, a Rust i tak pierwszy raz zagląda do wykonawców po półtorej minuty
const FOLLOW_AFTER_MS = 20_000;

/** Przy włączonych powiadomieniach trzyma w Ruście aktualną listę obserwowanych. */
export function useReleaseWatch(lang: Language, authed: boolean) {
  const on = releaseNotify.useValue();
  useEffect(() => {
    if (!on || !canNotify()) return;
    let timer = 0;
    const later = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(
        () => void followArtists(lang).catch(() => undefined),
        FOLLOW_AFTER_MS
      );
    };
    later();
    const off = subscribeSaved(later);
    return () => {
      window.clearTimeout(timer);
      off();
    };
  }, [on, lang, authed]);
}
