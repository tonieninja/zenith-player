import {
  Fragment,
  memo,
  useImperativeHandle,
  useMemo,
  useState,
  type KeyboardEvent,
  type Ref,
  type RefObject,
} from 'react';
import { invoke } from '@tauri-apps/api/core';
import { AudioLines, ExternalLink, History, Play, Search, X } from 'lucide-react';
import type { SearchSuggestion, Track } from '../../api/youtube';
import type { Language } from '../../i18n';
import { prettyKey, useKeyBindings } from '../../plugins/keyboardShortcuts';
import { useLatest } from '../../hooks/useLatest';
import { CAN_RECOGNIZE } from '../../utils/auxWindow';
import { coverAttrs } from '../../utils/covers';
import {
  addSearchHistory,
  loadSearchHistory,
  removeSearchHistory,
} from '../../utils/searchHistory';
import { trackTypeLabel } from '../../utils/tracks';
import { linkService, parseMusicLink, type MusicLink } from '../../utils/musicLink';
import { pushToast } from '../Toast';
import { useSuggestions } from './useSuggestions';
import './Search.css';

export const MAX_SEARCH_LENGTH = 200;

const linkPlays = (l: MusicLink) =>
  l.kind === 'track' || (l.kind === 'spotify' && /[/:]track[/:]/.test(l.url));
const linkLabel = (l: MusicLink, t: Record<'linkPlay' | 'linkJoin' | 'linkOpen', string>) =>
  linkPlays(l) ? t.linkPlay : l.kind === 'playlist' && l.join ? t.linkJoin : t.linkOpen;
const LIST_ID = 'search-suggest-list';

export type SearchBoxHandle = {
  setText: (text: string) => void;
  /** Link wklejony poza polem: trafia tutaj z podświetloną podpowiedzią „Odtwórz / Otwórz”. */
  showLink: (text: string) => void;
  /** Jak Enter w polu: szuka albo otwiera wklejony link. */
  submit: (text: string) => void;
};

type Row =
  | { kind: 'recent'; query: string }
  | { kind: 'text'; query: string; runs: SearchSuggestion['runs'] }
  | { kind: 'item'; item: Track; own?: boolean }
  | { kind: 'link'; link: MusicLink };

/** Pole wyszukiwania z podpowiedziami; tekst żyje tutaj, więc pisanie nie renderuje całej aplikacji. */
export const SearchBox = memo(function SearchBox({
  lang,
  t,
  inputRef,
  handleRef,
  onSearch,
  onPick,
  onLink,
  onPalette,
  hearing,
}: {
  lang: Language;
  t: Record<string, string>;
  inputRef: RefObject<HTMLInputElement | null>;
  handleRef: Ref<SearchBoxHandle>;
  onSearch: (query: string) => void;
  onPick: (item: Track) => void;
  onLink: (link: MusicLink) => void;
  onPalette: () => void;
  /** Trwa rozpoznawanie utworu z innego programu. */
  hearing: boolean;
}) {
  const paletteKey = useKeyBindings().palette[0];
  const [text, setText] = useState('');
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  const [recent, setRecent] = useState(loadSearchHistory);
  const q = text.trim();
  const link = useMemo(() => parseMusicLink(q), [q]);

  const hints = useSuggestions(link ? '' : q, lang);

  const rows = useMemo<Row[]>(() => {
    if (!q) return recent.map((query) => ({ kind: 'recent', query }));
    if (link) return [{ kind: 'link', link }];
    return [
      ...hints.own.map((item): Row => ({ kind: 'item', item, own: true })),
      ...hints.texts.map((s): Row => ({ kind: 'text', query: s.query, runs: s.runs })),
      ...hints.items.map((item): Row => ({ kind: 'item', item })),
    ];
  }, [q, recent, hints, link]);
  const shown = open && rows.length > 0;
  const current = shown ? rows[active] : undefined;

  const close = () => {
    setOpen(false);
    setActive(-1);
  };

  const submit = (raw: string) => {
    const query = raw.trim().slice(0, MAX_SEARCH_LENGTH).trim();
    if (!query) return;
    setText(query);
    close();
    setRecent(addSearchHistory(query));
    onSearch(query);
  };

  const submitRef = useLatest((value: string) => {
    const pasted = parseMusicLink(value.trim());
    if (pasted) onLink(pasted);
    else submit(value);
  });
  useImperativeHandle(
    handleRef,
    () => ({
      setText: (value: string) => {
        setText(value);
        setOpen(false);
        setActive(-1);
      },
      showLink: (value: string) => {
        setText(value.slice(0, MAX_SEARCH_LENGTH));
        setOpen(true);
        setActive(0);
        inputRef.current?.focus();
      },
      submit: (value: string) => submitRef.current(value),
    }),
    [inputRef, submitRef]
  );

  const choose = (row: Row) => {
    if (row.kind === 'link') {
      close();
      return onLink(row.link);
    }
    if (row.kind !== 'item') return submit(row.query);
    close();
    onPick(row.item);
  };

  const removeRecent = (query: string) => {
    const left = removeSearchHistory(query);
    setRecent(left);
    setActive((a) => Math.min(a, left.length - 1));
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.nativeEvent.isComposing) return;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      if (!rows.length) return;
      e.preventDefault();
      const n = rows.length;
      const from = shown ? active : -1;
      // -1 to samo pole: po ostatniej pozycji strzałka wraca do wpisanego tekstu, jak w YouTube Music
      setActive(
        e.key === 'ArrowDown' ? ((from + 2) % (n + 1)) - 1 : ((from + n + 1) % (n + 1)) - 1
      );
      setOpen(true);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (current) choose(current);
      else if (link) choose({ kind: 'link', link });
      else submit(text);
    } else if (e.key === 'Escape') {
      e.stopPropagation();
      if (shown) close();
      else if (text) setText('');
      else e.currentTarget.blur();
    } else if (
      e.key === 'Tab' &&
      !e.shiftKey &&
      (current?.kind === 'recent' || current?.kind === 'text')
    ) {
      // Tab przepisuje podświetloną podpowiedź do pola bez szukania, żeby dało się ją dopisać
      e.preventDefault();
      setText(current.query);
      setActive(-1);
    } else if (e.key === 'Delete' && current?.kind === 'recent') {
      e.preventDefault();
      removeRecent(current.query);
    }
  };

  return (
    <div className="titlebar-search no-window-drag" data-tour="search">
      <Search size={15} className="search-icon" />
      <input
        ref={inputRef}
        type="text"
        role="combobox"
        aria-expanded={shown}
        aria-controls={LIST_ID}
        aria-autocomplete="list"
        aria-activedescendant={current ? `${LIST_ID}-${active}` : undefined}
        placeholder={t.searchPlaceholder}
        aria-label={t.searchPlaceholder}
        className="search-input"
        value={text}
        maxLength={MAX_SEARCH_LENGTH}
        spellCheck={false}
        onChange={(e) => {
          const v = e.target.value;
          if (v.length >= MAX_SEARCH_LENGTH && text.length < MAX_SEARCH_LENGTH) {
            pushToast(t.searchTooLong, 'info');
          }
          setText(v.slice(0, MAX_SEARCH_LENGTH));
          setOpen(true);
          setActive(-1);
        }}
        onPaste={(e) => {
          const pasted = e.clipboardData.getData('text');
          if (pasted.length + text.length > MAX_SEARCH_LENGTH) {
            pushToast(t.searchTooLong, 'info');
          }
        }}
        onFocus={() => setOpen(true)}
        onClick={() => setOpen(true)}
        onBlur={close}
        onKeyDown={onKeyDown}
      />
      {paletteKey && !text && (
        <button
          type="button"
          className="search-palette-btn"
          aria-label={`${t.paletteTitle} (${prettyKey(paletteKey)})`}
          title={t.paletteTitle}
          onClick={onPalette}
        >
          {prettyKey(paletteKey)}
        </button>
      )}
      {CAN_RECOGNIZE && (
        <button
          type="button"
          className={`search-recognize-btn${hearing ? ' active' : ''}`}
          aria-pressed={hearing}
          aria-label={t.recognize}
          title={hearing ? t.recStop : t.recHint}
          data-testid="recognize"
          onClick={() => void invoke('recognize_toggle')}
        >
          <AudioLines size={15} />
        </button>
      )}
      {shown && (
        <div
          id={LIST_ID}
          role="listbox"
          aria-label={q ? t.searchSuggestions : t.recentSearches}
          className="search-suggest"
          // klik w listę nie może zabrać fokusu polu, bo blur zamknąłby ją przed kliknięciem
          onMouseDown={(e) => e.preventDefault()}
        >
          {rows.map((row, i) => (
            <Fragment key={i}>
              {i > 0 && (row.kind === 'item') !== (rows[i - 1]!.kind === 'item') && (
                <div className="search-suggest-sep" aria-hidden />
              )}
              <div
                id={`${LIST_ID}-${i}`}
                role="option"
                aria-selected={i === active}
                className={`search-suggest-row${i === active ? ' active' : ''}`}
                onMouseMove={() => i !== active && setActive(i)}
                onClick={() => choose(row)}
              >
                {row.kind === 'link' ? (
                  <>
                    {linkPlays(row.link) ? (
                      <Play size={18} aria-hidden />
                    ) : (
                      <ExternalLink size={18} aria-hidden />
                    )}
                    <span className="search-suggest-text">
                      {linkLabel(row.link, t).replace('{service}', () => linkService(row.link))}
                    </span>
                  </>
                ) : row.kind === 'item' ? (
                  <>
                    <img
                      alt=""
                      className={`search-suggest-cover${row.item.type === 'artist' || row.item.type === 'profile' ? ' round' : ''}`}
                      loading="lazy"
                      decoding="async"
                      {...coverAttrs(row.item, 'thumb')}
                    />
                    <span className="search-suggest-meta">
                      <span className="search-suggest-title">{row.item.title}</span>
                      <span className="search-suggest-sub">
                        {[row.own ? t.searchOwn : trackTypeLabel(row.item, t), row.item.artist]
                          .filter(Boolean)
                          .join(' • ')}
                      </span>
                    </span>
                  </>
                ) : (
                  <>
                    {row.kind === 'recent' ? (
                      <History size={18} aria-hidden />
                    ) : (
                      <Search size={18} aria-hidden />
                    )}
                    <span className="search-suggest-text">
                      {row.kind === 'recent'
                        ? row.query
                        : row.runs.map((r, j) => (r.bold ? <b key={j}>{r.text}</b> : r.text))}
                    </span>
                    {row.kind === 'recent' && (
                      <button
                        type="button"
                        tabIndex={-1}
                        className="search-suggest-remove"
                        aria-label={t.searchRemoveRecent}
                        title={t.searchRemoveRecent}
                        onClick={(e) => {
                          e.stopPropagation();
                          removeRecent(row.query);
                        }}
                      >
                        <X size={15} />
                      </button>
                    )}
                  </>
                )}
              </div>
            </Fragment>
          ))}
        </div>
      )}
    </div>
  );
});
