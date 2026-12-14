import { type KeyboardEvent, type ReactNode, useEffect, useMemo, useState } from 'react';
import { AppWindow, Archive, ListMusic, Search, SlidersHorizontal, Zap } from 'lucide-react';
import { useOwnShelf } from '../api/library';
import type { Track } from '../api/youtube';
import type { Browse } from '../app/useBrowse';
import type { FeedState } from '../app/useFeedState';
import type { HomeFeed } from '../app/useHome';
import type { LibraryState } from '../app/useLibraryState';
import type { Navigation } from '../app/useNavigation';
import { LIBRARY_CATEGORIES } from '../constants/library';
import { type Language, type Strings, translations } from '../i18n';
import {
  comboOf,
  KEY_ACTIONS,
  type KeyAction,
  PLAYBACK_ACTIONS,
  prettyKey,
  useKeyBindings,
  WINDOW_ACTIONS,
} from '../plugins/keyboardShortcuts';
import { coverAttrs } from '../utils/covers';
import { type Pin, sidebarLists } from '../utils/playlists';
import { queryWords, searchText, textMatches } from '../utils/settingsSearch';
import { trackTypeLabel } from '../utils/tracks';
import { MAX_SEARCH_LENGTH } from './search/SearchBox';
import { useSuggestions } from './search/useSuggestions';
import {
  findSettings,
  loadSearchTexts,
  SETTINGS,
  SETTINGS_CATEGORIES,
  type SettingsCategory,
  settingHidden,
  settingText,
} from './settings/registry';
import { ModalOverlay } from './ui/ModalOverlay';
import './CommandPalette.css';

const LIST_ID = 'command-palette-list';
// paleta sama szuka muzyki, więc te dwie akcje prowadziłyby z niej donikąd
const ACTIONS = [...PLAYBACK_ACTIONS, ...WINDOW_ACTIONS].filter(
  (a) => a !== 'palette' && a !== 'search'
);

type Row = {
  key: string;
  icon: ReactNode;
  text: string;
  sub?: string;
  combo?: string;
  run: () => void;
};
type Group = { name: string; rows: Row[] };

interface CommandPaletteProps {
  lang: Language;
  t: Strings;
  nav: Navigation;
  home: HomeFeed;
  browse: Browse;
  feeds: FeedState;
  library: LibraryState;
  hasTaste: boolean;
  runAction: (action: KeyAction) => void;
  openPin: (item: Pin) => void;
  onSearch: (query: string) => void;
  onPick: (item: Track) => void;
  onRadioMany: () => void;
  onMoveMusic: () => void;
  onClose: () => void;
}

/** Jedno pole na wszystko: strony, akcje, playlisty, ustawienia i muzyka. */
export function CommandPalette({
  lang,
  t,
  nav,
  home,
  browse,
  feeds,
  library,
  hasTaste,
  runAction,
  openPin,
  onSearch,
  onPick,
  onRadioMany,
  onMoveMusic,
  onClose,
}: CommandPaletteProps) {
  const [text, setText] = useState('');
  const [active, setActive] = useState(0);
  const [textsReady, setTextsReady] = useState(false);
  useEffect(() => void loadSearchTexts().then(() => setTextsReady(true)), []);
  const bindings = useKeyBindings();
  const { collections } = useOwnShelf();
  const { libAuthed, userPlaylists } = library;
  const query = text.trim();
  const { own, items } = useSuggestions(query, lang);

  const groups = useMemo<Group[]>(() => {
    const words = queryWords(query);
    const en = translations.en;
    // zapytanie bez liter łacińskich nie ma słów do porównania, więc pasuje tylko do muzyki
    const fits = (...texts: string[]) =>
      !query || (words.length > 0 && textMatches(searchText(texts), words));
    const catName = (c: SettingsCategory) => (c === 'plugins' ? t.plugins : t[`settingsCat_${c}`]);

    const page = (key: string, name: string, run: () => void, sub?: string): Row => ({
      key,
      icon: <AppWindow size={18} aria-hidden />,
      text: name,
      sub,
      run,
    });
    const pages = [
      page('home', t.home, () => void home.loadHome()),
      page('explore', t.explore, () => void browse.loadExplore()),
      ...(libAuthed || hasTaste ? [page('for-you', t.forYou, () => void browse.openForYou())] : []),
      page('radio-many', t.radioMany, onRadioMany),
      page('move-music', t.moveTitle, onMoveMusic),
      ...(hasTaste ? [page('recap', t.recapTitle, () => nav.navigateTo('recap'))] : []),
      ...LIBRARY_CATEGORIES.filter((c) => libAuthed || !c.account).map((c) =>
        page(`library-${c.id}`, t[c.labelKey], () => nav.openLibrary(c.id), t.library)
      ),
      ...(query ? SETTINGS_CATEGORIES : (['plugins'] as const)).map((c) =>
        page(`cat-${c}`, catName(c), () => nav.openSettings(c), t.settings)
      ),
    ].filter((r) => fits(r.text, r.sub ?? ''));
    const actions = ACTIONS.filter((a) =>
      fits(t[KEY_ACTIONS[a].label], en[KEY_ACTIONS[a].label])
    ).map((a) => ({
      key: a,
      icon: <Zap size={18} aria-hidden />,
      text: t[KEY_ACTIONS[a].label],
      combo: bindings[a][0],
      run: () => runAction(a),
    }));
    if (!query)
      return [
        { name: t.palettePages, rows: pages },
        { name: t.paletteActions, rows: actions },
      ];

    const lists = sidebarLists(userPlaylists, collections)
      .filter((p) => fits(p.title))
      .map((p) => ({
        key: `list-${p.id}`,
        icon: p.id.startsWith('lib:') ? (
          <Archive size={18} aria-hidden />
        ) : (
          <ListMusic size={18} aria-hidden />
        ),
        text: p.title,
        run: () => openPin(p),
      }));
    const hits = findSettings(query);
    const settings = SETTINGS.filter(
      (e) => hits.has(e.id) && !settingHidden(e, libAuthed, feeds.hiddenShelves)
    )
      // trafienie w nazwę przed trafieniem w opcję w środku
      .sort((a, b) => Number(hits.get(a.id) !== 'title') - Number(hits.get(b.id) !== 'title'))
      .map((e) => ({
        key: `setting-${e.id}`,
        icon: <SlidersHorizontal size={18} aria-hidden />,
        text: settingText(e, lang).name,
        sub: catName(e.cat),
        run: () => nav.openSettings(e.cat, e.id),
      }));
    const music: Row[] = [
      {
        key: 'search',
        icon: <Search size={18} aria-hidden />,
        text: t.paletteMusic.replace('{q}', () => query),
        run: () => onSearch(query),
      },
      ...[...own, ...items].map((item) => ({
        key: `item-${item.id}`,
        icon: (
          <img
            alt=""
            className={`search-suggest-cover${item.type === 'artist' || item.type === 'profile' ? ' round' : ''}`}
            decoding="async"
            {...coverAttrs(item, 'thumb')}
          />
        ),
        text: item.title,
        sub: [trackTypeLabel(item, t), item.artist].filter(Boolean).join(' • '),
        run: () => onPick(item),
      })),
    ];
    return [
      { name: t.palettePages, rows: pages.slice(0, 4) },
      { name: t.paletteActions, rows: actions.slice(0, 5) },
      { name: t.playlistsTitle, rows: lists.slice(0, 5) },
      { name: t.settings, rows: settings.slice(0, 5) },
      // na końcu, bo podpowiedzi przychodzą z sieci i nie mogą przesuwać tego, co już wybrane
      { name: 'YouTube Music', rows: music },
    ].filter((g) => g.rows.length);
    // textsReady: teksty pozostałych języków dochodzą po otwarciu i zmieniają trafienia
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    query,
    own,
    items,
    t,
    lang,
    bindings,
    collections,
    userPlaylists,
    libAuthed,
    hasTaste,
    textsReady,
  ]);

  const rows = groups.flatMap((g) => g.rows);
  const at = Math.min(active, rows.length - 1);
  useEffect(() => {
    document.getElementById(`${LIST_ID}-${at}`)?.scrollIntoView({ block: 'nearest' });
  }, [at]);

  const choose = (row: Row | undefined) => {
    if (!row) return;
    onClose();
    row.run();
  };
  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.nativeEvent.isComposing) return;
    const step = { ArrowDown: 1, ArrowUp: -1, PageDown: 8, PageUp: -8 }[e.key];
    const combo = comboOf(e.nativeEvent);
    if (step) {
      const to = at + step;
      const wrap = Math.abs(step) === 1;
      setActive(
        wrap ? (to + rows.length) % rows.length : Math.min(rows.length - 1, Math.max(0, to))
      );
    } else if (e.key === 'Enter') choose(rows[at]);
    else if (combo && bindings.palette.includes(combo)) onClose();
    else return;
    e.preventDefault();
  };

  let i = -1;
  return (
    <ModalOverlay
      className="command-palette-overlay"
      testId="command-palette"
      label={t.paletteTitle}
      onClick={onClose}
      onEscape={onClose}
    >
      <div
        className="command-palette"
        aria-label={t.paletteTitle}
        role="group"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="command-palette-field">
          <Search size={18} aria-hidden />
          <input
            autoFocus
            type="text"
            role="combobox"
            aria-expanded
            aria-controls={LIST_ID}
            aria-autocomplete="list"
            aria-activedescendant={`${LIST_ID}-${at}`}
            aria-label={t.palettePlaceholder}
            placeholder={t.palettePlaceholder}
            value={text}
            maxLength={MAX_SEARCH_LENGTH}
            spellCheck={false}
            autoComplete="off"
            onChange={(e) => {
              setText(e.target.value);
              setActive(0);
            }}
            onKeyDown={onKeyDown}
          />
        </div>
        <div
          id={LIST_ID}
          role="listbox"
          aria-label={t.paletteTitle}
          className="command-palette-list"
          // klik w listę nie może zabrać fokusu polu, bo strzałki przestałyby działać
          onMouseDown={(e) => e.preventDefault()}
        >
          {groups.map((g) => (
            <div key={g.name} role="group" aria-label={g.name}>
              <div className="command-palette-group" aria-hidden>
                {g.name}
              </div>
              {g.rows.map((row) => {
                i += 1;
                const n = i;
                return (
                  <div
                    key={row.key}
                    id={`${LIST_ID}-${n}`}
                    role="option"
                    aria-selected={n === at}
                    className={`search-suggest-row${n === at ? ' active' : ''}`}
                    onMouseMove={() => n !== at && setActive(n)}
                    onClick={() => choose(row)}
                  >
                    {row.icon}
                    <span className="search-suggest-meta">
                      <span className="search-suggest-title">{row.text}</span>
                      {row.sub && <span className="search-suggest-sub">{row.sub}</span>}
                    </span>
                    {row.combo && <kbd>{prettyKey(row.combo)}</kbd>}
                  </div>
                );
              })}
            </div>
          ))}
        </div>
      </div>
    </ModalOverlay>
  );
}
