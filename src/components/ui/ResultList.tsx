import { memo, type MouseEvent } from 'react';
import type { Track } from '../../api/youtube';
import { useSelection } from '../../hooks/useSelection';
import { coverAttrs } from '../../utils/covers';
import { ctxTrackAttr } from '../../utils/tracks';
import { EpisodeNote } from './EpisodeNote';
import { ExplicitBadge } from './ExplicitBadge';
import { RowPlayIcon } from './NowPlayingMark';
import { OwnPlays } from './OwnPlays';
import { SelectionBar, type RowsRemoval } from './SelectionBar';
import { WindowedList } from './WindowedList';

const ResultRow = memo(function ResultRow({
  item,
  badge,
  onClick,
  ...select
}: {
  item: Track;
  badge: string | null;
  onClick: (item: Track, e: MouseEvent) => void;
  'data-row'?: number;
  'aria-pressed'?: boolean;
}) {
  return (
    <button
      data-ctx-track={ctxTrackAttr(item)}
      className={`search-result-row search-result-type-${item.type}`}
      onClick={(e) => onClick(item, e)}
      {...select}
    >
      <div className="search-result-cover-wrap">
        <img
          alt=""
          className="search-result-cover"
          loading="lazy"
          decoding="async"
          {...coverAttrs(item, 'thumb')}
        />
        <RowPlayIcon id={item.id} />
      </div>
      <div className="search-result-meta">
        <span className="search-result-title">{item.title}</span>
        <span className="search-result-artist">
          <ExplicitBadge on={item.explicit} />
          {item.artist}
          {item.playCount && ` • ${item.playCount}`}
          <EpisodeNote track={item} />
        </span>
      </div>
      <OwnPlays track={item} />
      {badge && <span className="search-result-badge">{badge}</span>}
    </button>
  );
});

/** Wiersze wyników i Biblioteki: okładka, tytuł, wykonawca i plakietka z rodzajem. */
export function ResultList({
  items,
  badge,
  onClick,
  remove,
}: {
  items: Track[];
  badge: (item: Track) => string | null;
  onClick: (item: Track, e: MouseEvent) => void;
  remove?: RowsRemoval;
}) {
  const sel = useSelection(items);
  return (
    <>
      <WindowedList
        className="library-list"
        count={items.length}
        onClickCapture={sel.onClickCapture}
        renderRow={(i) => (
          <ResultRow
            key={items[i].id}
            item={items[i]}
            badge={badge(items[i])}
            onClick={onClick}
            {...sel.row(i)}
          />
        )}
      />
      <SelectionBar sel={sel} remove={remove} />
    </>
  );
}
