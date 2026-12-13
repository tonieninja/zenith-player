import { type RefObject, useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { openDropped } from '../api/localLibrary';
import { joinPlaylist } from '../api/playlistManager';
import { findOnYoutube } from '../api/spotify';
import { searchSongsStrict, type Track } from '../api/youtube';
import { addLocalFolders } from '../components/LocalFilesSetting';
import type { SearchBoxHandle } from '../components/search/SearchBox';
import { pushToast } from '../components/Toast';
import { useLatest } from '../hooks/useLatest';
import { currentLang, type Language, translations } from '../i18n';
import { pluginManager } from '../plugins';
import type { ViewTab } from '../types/views';
import { type MusicLink, parseMusicLink } from '../utils/musicLink';
import { listReleases } from '../utils/releases';
import type { Dialogs } from './useDialogs';
import type { LibraryState } from './useLibraryState';

/** Zdarzenie `zenith-recognize`: początek słuchania albo jego koniec z wynikiem; `error` to klucz tekstu. */
export interface Recognition {
  on: boolean;
  found?: { title: string; artist: string };
  error?:
    'recSilence' | 'recNone' | 'recBusy' | 'recBlocked' | 'recOwn' | 'recNoParec' | 'errNetwork';
}

interface MusicLinksDeps {
  library: LibraryState;
  dialogs: Dialogs;
  searchBoxRef: RefObject<SearchBoxHandle | null>;
  langRef: RefObject<Language>;
  navigateTo: (tab: ViewTab) => void;
  openNewReleases: () => void;
  handleSearch: (rawQuery: string, language?: Language) => void;
  openBrowsePage: (item: Track) => void;
  openCollectionPage: (collection: Track) => Promise<void>;
  loadUserPlaylists: () => Promise<void>;
  handleItemClick: (
    track: Track,
    sectionTitle?: string,
    sectionItems?: Track[],
    play?: boolean,
    startAt?: number
  ) => Promise<void>;
  startFromVideoRef: RefObject<(id: string, polite: boolean) => Promise<boolean>>;
}

export function useMusicLinks({
  library,
  dialogs,
  searchBoxRef,
  langRef,
  navigateTo,
  openNewReleases,
  handleSearch,
  openBrowsePage,
  openCollectionPage,
  loadUserPlaylists,
  handleItemClick,
  startFromVideoRef,
}: MusicLinksDeps) {
  const { libAuthed, showLibrary } = library;
  const { setMoveLink } = dialogs;
  // klik w powiadomienie: jedna premiera otwiera swój album, kilka stronę nowości
  const openReleaseRef = useLatest(async (id: string) => {
    const list = id ? await listReleases().catch(() => []) : [];
    const one = list.find((r) => r.id === id);
    if (one) await openCollectionPage(one);
    else openNewReleases();
  });
  const playLinkRef = useLatest(async (id: string) => {
    // link zenith:// może otworzyć dowolna strona, więc nie przerywa tego, co gra: czeka jako następny
    if (pluginManager.isEnabled('zenith-links')) await startFromVideoRef.current(id, true);
  });

  const [hearing, setHearing] = useState(false);
  const recognizedRef = useLatest(({ on, found, error }: Recognition) => {
    setHearing(on);
    const tt = translations[currentLang()];
    if (error) pushToast(tt[error], 'error');
    if (!found) return;
    const name = [found.artist, found.title].filter(Boolean).join(' – ');
    pushToast(
      tt.recFound.replace('{name}', () => name),
      'success'
    );
    searchBoxRef.current?.submit(`${found.title} ${found.artist}`.trim());
  });

  // pliki grają od razu, foldery lądują w „Z komputera”, tak jak dodane w ustawieniach
  const openPathsRef = useLatest((paths: string[]) => {
    void openDropped(paths).then(
      ({ tracks, folders }) => {
        const tt = translations[currentLang()];
        if (tracks.length) void handleItemClick(tracks[0], tt.libLocal, tracks);
        if (folders.length) {
          if (addLocalFolders(folders)) pushToast(tt.dropFoldersAdded);
          if (!tracks.length) {
            showLibrary('local');
            navigateTo('library');
          }
        }
        if (!tracks.length && !folders.length) pushToast(tt.dropNothing, 'error');
      },
      () => undefined
    );
  });

  const openMusicLinkRef = useLatest(async (link: MusicLink) => {
    const L = translations[langRef.current];
    const failed = () => pushToast(L.linkFailed, 'error');
    const bare = (id: string, type: Track['type']): Track => ({
      id,
      type,
      title: '',
      artist: '',
      cover: '',
    });
    try {
      switch (link.kind) {
        case 'track':
          if (!(await startFromVideoRef.current(link.id, false))) failed();
          return;
        case 'playlist':
        case 'album':
          if (link.kind === 'playlist' && link.join) {
            if (!libAuthed) return pushToast(L.linkJoinAccount, 'info');
            // YouTube odmawia też komuś, kto już należy do listy, więc lista otwiera się tak czy inaczej
            await joinPlaylist(link.id, link.join, langRef.current).then(
              () => {
                pushToast(L.linkJoined, 'success');
                void loadUserPlaylists();
              },
              () => pushToast(L.linkJoinFailed, 'error', 6000)
            );
          }
          return void handleItemClick(bare(link.id, link.kind));
        case 'artist':
          return openBrowsePage(bare(link.id, 'artist'));
        case 'handle': {
          const id = await invoke<string | null>('ytm_resolve_url', {
            lang: langRef.current,
            path: link.path,
          });
          if (id?.startsWith('UC')) openBrowsePage(bare(id, 'artist'));
          else failed();
          return;
        }
        case 'spotify': {
          const meta = await invoke<{
            kind: string;
            title: string;
            artist: string;
            durationSec: number | null;
          }>('spotify_link_meta', { url: link.url });
          if (meta.kind === 'track') {
            const { sure } = await findOnYoutube({ ...meta }, (q) =>
              searchSongsStrict(q, langRef.current)
            );
            if (!sure || !(await startFromVideoRef.current(sure.id, false))) failed();
          } else if (meta.kind === 'artist') {
            handleSearch(meta.title);
          } else {
            setMoveLink(link.url);
          }
          return;
        }
      }
    } catch {
      failed();
    }
  });
  const openMusicLink = useCallback(
    (link: MusicLink) => void openMusicLinkRef.current(link),
    [openMusicLinkRef]
  );

  // Ctrl+V z linkiem poza polem tekstowym wkleja go do wyszukiwarki z podpowiedzią „Odtwórz / Otwórz”
  useEffect(() => {
    const onPaste = (e: ClipboardEvent) => {
      if ((e.target as HTMLElement | null)?.closest?.('input, textarea, [contenteditable]')) return;
      const text = e.clipboardData?.getData('text').trim() ?? '';
      if (!parseMusicLink(text)) return;
      e.preventDefault();
      searchBoxRef.current?.showLink(text);
    };
    document.addEventListener('paste', onPaste);
    return () => document.removeEventListener('paste', onPaste);
  }, [searchBoxRef]);

  return { openReleaseRef, playLinkRef, openPathsRef, openMusicLink, recognizedRef, hearing };
}

export type MusicLinks = ReturnType<typeof useMusicLinks>;
