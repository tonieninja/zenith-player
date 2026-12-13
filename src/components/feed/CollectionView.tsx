import { memo, useDeferredValue, useMemo, useRef, useState } from 'react';
import { ArrowDownWideNarrow, ArrowUpNarrowWide, Pause, Play, Shuffle } from 'lucide-react';
import type { OpenedCollection, Track } from '../../api/youtube';
import { currentLang, type translations } from '../../i18n';
import { useSelection } from '../../hooks/useSelection';
import { coverAttrs, isPlaceholderCover } from '../../utils/covers';
import { formatTime } from '../../utils/playback';
import { ctxTrackAttr } from '../../utils/tracks';
import {
  filterList,
  PLAIN_VIEW,
  sortList,
  type ListSort,
  type ListView,
} from '../../utils/listView';
import { Select } from '../ui/Select';
import { SelectionBar, type RowsRemoval } from '../ui/SelectionBar';
import { WindowedList } from '../ui/WindowedList';
import { ExplicitBadge } from '../ui/ExplicitBadge';
import { OwnPlays } from '../ui/OwnPlays';
import { HeroBackdrop } from '../FeedUI';
import { CollectionActions, type OnSave } from './CollectionActions';
import { PlaylistSuggestions } from './PlaylistSuggestions';
import { fmtTotal, tracksLabel } from '../../utils/playlists';
import { NowPlayingBars } from '../ui/NowPlayingMark';
import { toggleNowPlaying, useNowPlaying } from '../../utils/nowPlaying';

// numer, a przy granym utworze słupki; po najechaniu start albo pauza
function CollectionIndex({ id, n }: { id: string; n: number }) {
  const state = useNowPlaying(id);
  const Icon = state === 'playing' ? Pause : Play;
  return (
    <span
      className="artist-song-index collection-index"
      aria-hidden
      onClick={
        state
          ? (e) => {
              e.stopPropagation();
              toggleNowPlaying();
            }
          : undefined
      }
    >
      <span className="collection-index-num">
        {state ? <NowPlayingBars paused={state === 'paused'} /> : n}
      </span>
      <Icon className="collection-index-play" size={14} fill="currentColor" />
    </span>
  );
}

type T = (typeof translations)['en'];

// liczbę utworów podajemy sami, więc ta z bylinu YouTube Music byłaby w nagłówku drugi raz
const COUNT_PART = /^\d[\d.,\s]*\s*(?:songs?|tracks?|utw\p{L}*|episodes?|odcink\p{L}*)$/iu;

// powrót z wykonawcy na długą listę ma ją pokazać tak, jak została
const views = new Map<string, ListView>();

export const CollectionView = memo(function CollectionView({
  collection,
  kind,
  allItems,
  items,
  keep,
  album,
  currentId,
  onItemClick,
  onPlay,
  onSave,
  onQueue,
  onRadio,
  remove,
  onAdd,
  t,
}: {
  collection: OpenedCollection;
  kind: string;
  allItems: Track[];
  /** Bez ukrytych utworów i zablokowanych wykonawców. */
  items: Track[];
  keep: (track: Track) => boolean;
  album: boolean;
  currentId?: string;
  onItemClick: (track: Track, sectionTitle?: string, sectionItems?: Track[]) => void;
  onPlay: (mode: 'all' | 'shuffle', items: Track[]) => void;
  onSave: OnSave;
  onQueue: (tracks: Track[], title: string) => void;
  onRadio: (collection: OpenedCollection) => void;
  /** Tylko dla Ulubionych i własnych playlist. */
  remove?: RowsRemoval;
  /** Tylko dla własnych playlist: dopisuje podpowiedziany utwór. */
  onAdd?: (track: Track) => Promise<boolean>;
  t: T;
}) {
  const [view, setView] = useState(() => views.get(collection.id) ?? PLAIN_VIEW);
  const listTop = useRef<HTMLDivElement | null>(null);
  const change = (patch: Partial<ListView>) => {
    const next = { ...view, ...patch };
    views.set(collection.id, next);
    setView(next);
    // pasek jest przyklejony, więc z głębi listy wyniki zaczynałyby się nad ekranem
    const top = listTop.current;
    const box = top?.closest('.content-scrollable');
    if (top && box && top.getBoundingClientRect().top < box.getBoundingClientRect().top)
      top.scrollIntoView({ block: 'start', behavior: 'instant' });
  };
  const query = useDeferredValue(view.query);
  const sorted = useMemo(
    () => sortList(items, view.by, view.desc, currentLang()),
    [items, view.by, view.desc]
  );
  const rows = useMemo(() => filterList(sorted, query), [sorted, query]);
  const sel = useSelection(rows);

  const owner = collection.artist
    .split(' • ')
    .map((x) => x.trim())
    .filter((x) => x && !COUNT_PART.test(x))
    .join(' • ');
  const total = items.every((i) => i.durationSec)
    ? items.reduce((s, i) => s + (i.durationSec || 0), 0)
    : 0;
  const meta = [owner, tracksLabel(items.length, t), total ? fmtTotal(total) : ''].filter(Boolean);
  // playlista z wyników bez miniatury ma okładkę z liter, a YTM pokazuje wtedy okładkę pierwszego utworu
  const ownCover = [collection.coverLarge, collection.cover].some(
    (u) => u && !isPlaceholderCover(u)
  );
  const cover = ownCover ? collection : items[0];

  return (
    <div className="collection-view">
      <section className="collection-hero" aria-labelledby="collection-title">
        {cover && <HeroBackdrop track={cover} className="collection-backdrop" size="thumb" />}
        {cover && (
          <img
            className="collection-cover"
            alt=""
            width={200}
            height={200}
            decoding="async"
            fetchPriority="high"
            {...coverAttrs(cover, 'large')}
          />
        )}
        <div className="collection-hero-text">
          <span className="collection-kind">{kind}</span>
          <h1 id="collection-title" className="collection-title">
            {collection.title}
          </h1>
          <p className="collection-meta">{meta.join(' • ')}</p>
          <div className="artist-hero-actions">
            <button
              type="button"
              className="feed-hero-play artist-play-all"
              onClick={() => onPlay('all', rows)}
            >
              <Play size={20} fill="currentColor" /> {t.artistPlayAll}
            </button>
            <button
              type="button"
              className="primary-action-btn artist-action-btn"
              onClick={() => onPlay('shuffle', rows)}
            >
              <Shuffle size={18} /> {t.shuffle}
            </button>
            <CollectionActions
              collection={collection}
              items={allItems}
              keep={keep}
              onSave={onSave}
              onQueue={onQueue}
              onRadio={onRadio}
              t={t}
            />
          </div>
        </div>
      </section>

      <div ref={listTop} />
      {items.length > 1 && (
        <div className="collection-tools">
          <input
            type="search"
            data-find=""
            className="lib-input"
            aria-label={t.libSearch}
            placeholder={t.libSearch}
            value={view.query}
            onChange={(e) => change({ query: e.target.value })}
          />
          <Select<ListSort>
            value={view.by}
            ariaLabel={t.libSort}
            onChange={(by) => change({ by, desc: false })}
            options={[
              { value: 'order', label: album ? t.sortAlbumOrder : t.libSortOrder },
              { value: 'title', label: t.libSortTitle },
              { value: 'artist', label: t.libSortArtist },
              ...(album ? [] : [{ value: 'album' as const, label: t.typeAlbum }]),
              { value: 'time', label: t.sortTime },
            ]}
          />
          <button
            type="button"
            className="np-cancel-btn"
            aria-label={t.sortReverse}
            title={t.sortReverse}
            aria-pressed={view.desc}
            onClick={() => change({ desc: !view.desc })}
          >
            {view.desc ? <ArrowDownWideNarrow size={16} /> : <ArrowUpNarrowWide size={16} />}
          </button>
        </div>
      )}
      {!rows.length && view.query && (
        <p className="empty-state-message" role="status">
          {t.noResults}
        </p>
      )}
      <WindowedList
        className={'collection-tracks' + (album ? ' is-album' : '')}
        count={rows.length}
        onClickCapture={sel.onClickCapture}
        renderRow={(i) => {
          const item = rows[i];
          return (
            <button
              key={`${item.id}-${i}`}
              type="button"
              className={
                'search-result-row artist-song-row collection-row' +
                (item.id === currentId ? ' is-current' : '')
              }
              aria-current={item.id === currentId ? 'true' : undefined}
              data-ctx-track={ctxTrackAttr(item)}
              {...sel.row(i)}
              onClick={() => onItemClick(item, collection.title, sorted)}
            >
              <CollectionIndex id={item.id} n={(album ? items.indexOf(item) : i) + 1} />
              {!album && (
                <div className="search-result-cover-wrap artist-song-cover">
                  <img
                    alt=""
                    className="search-result-cover"
                    loading="lazy"
                    decoding="async"
                    {...coverAttrs(item, 'thumb')}
                  />
                </div>
              )}
              <div className="search-result-meta">
                <span className="search-result-title">{item.title}</span>
                <span className="search-result-artist">
                  <ExplicitBadge on={item.explicit} />
                  {item.artist}
                </span>
              </div>
              {!album && <span className="collection-row-album">{item.album}</span>}
              {item.playCount && <span className="row-play-count">{item.playCount}</span>}
              <OwnPlays track={item} />
              {!!item.durationSec && (
                <span className="artist-song-duration">{formatTime(item.durationSec)}</span>
              )}
            </button>
          );
        }}
      />
      {onAdd && collection.suggest && !collection.partial && !query && (
        <PlaylistSuggestions
          key={collection.suggest}
          token={collection.suggest}
          items={allItems}
          keep={keep}
          currentId={currentId}
          onItemClick={onItemClick}
          onAdd={onAdd}
        />
      )}
      <SelectionBar sel={sel} remove={remove} />
    </div>
  );
});
