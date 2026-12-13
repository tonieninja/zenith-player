import { Fragment, memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef } from 'react';
import { useReorder } from '../../hooks/useReorder';
import { GripVertical, MoreHorizontal, Trash2, X } from 'lucide-react';
import type { Track } from '../../api/youtube';
import { coverAttrs } from '../../utils/covers';
import { ctxTrackAttr } from '../../utils/tracks';
import { useSelection } from '../../hooks/useSelection';
import { useWindowedList } from '../../hooks/useWindowedList';
import { RadioChips, type RadioState } from './RadioChips';
import { PopoverMenu, type PopoverItem } from '../ui/PopoverMenu';
import { ExplicitBadge, SuggestedBadge } from '../ui/ExplicitBadge';
import { FlagRow } from '../ui/FlagRow';
import { SelectionBar } from '../ui/SelectionBar';
import type { QueueSortBy } from '../../api/feel';
import { autoplaySimilar, queueSections, type QueueSection } from '../../utils/queue';
import { fmtTotal, tracksLabel } from '../../utils/playlists';
import type { translations } from '../../i18n';

// ta sama wysokość co .queue-section w styles/queue.css
const SECTION_HEIGHT = 30;
const NO_TRACKS: Track[] = [];

type QueueDrawerProps = {
  open: boolean;
  queue: Track[];
  queueIndex: number;
  /** Nazwa albumu, playlisty czy radia, z którego leci reszta kolejki. */
  source?: string | null;
  t: (typeof translations)['en'];
  onClose: () => void;
  onSelectTrack: (index: number, track: Track) => void;
  onRemoveTrack?: (index: number | number[]) => void;
  onClearQueue?: () => void;
  onRemovePlayed?: () => void;
  onSave?: () => void;
  onReorder?: (from: number, to: number) => void;
  onSort?: (by: QueueSortBy) => void;
  sortProgress?: { done: number; total: number } | null;
  tempoSort?: boolean;
  radio?: RadioState | null;
  onTuneRadio?: (index: number) => void;
};

export const QueueDrawer = memo(function QueueDrawer({
  open,
  queue,
  queueIndex,
  source = null,
  t,
  onClose,
  onSelectTrack,
  onRemoveTrack,
  onClearQueue,
  onRemovePlayed,
  onSave,
  onReorder,
  onSort,
  sortProgress = null,
  tempoSort = false,
  radio = null,
  onTuneRadio,
}: QueueDrawerProps) {
  const listRef = useRef<HTMLDivElement | null>(null);
  const sections = useMemo(() => queueSections(queue, queueIndex), [queue, queueIndex]);
  const win = useWindowedList(open ? queue.length : 0, {
    scrollSelf: true,
    headers: { at: sections.map((s) => s.at), height: SECTION_HEIGHT },
  });
  const winListRef = win.listRef;
  const sel = useSelection(open ? queue : NO_TRACKS);
  const setListRef = useCallback(
    (el: HTMLDivElement | null) => {
      listRef.current = el;
      winListRef(el);
    },
    [winListRef]
  );

  // przewijamy raz na otwarcie: lista ucieka spod kursora, gdy następny utwór zacznie się w trakcie przeglądania
  const shown = useRef(false);
  useLayoutEffect(() => {
    const list = listRef.current;
    if (!open) shown.current = false;
    if (!open || shown.current || !list) return;
    const top = win.rowTop(queueIndex);
    if (top === null) return;
    shown.current = true;
    list.scrollTop = Math.max(0, top - SECTION_HEIGHT - 12);
  });

  const { moving, grab, rowClass } = useReorder(listRef, queue.length, onReorder);

  // wiersz po przestawieniu montuje się od nowa (klucz z indeksem), więc fokus wraca do niego ręcznie
  const focusAfterMove = useRef<number | null>(null);
  useEffect(() => {
    const to = focusAfterMove.current;
    if (to === null) return;
    focusAfterMove.current = null;
    listRef.current
      ?.querySelector<HTMLElement>(`[data-reorder="${to}"] .queue-drawer-select`)
      ?.focus();
  }, [queue]);

  if (!open) return null;

  const sectionTitle = (kind: QueueSection['kind']) => {
    if (kind === 'now') return t.nowPlaying;
    if (kind === 'played') return t.queuePlayed;
    if (kind === 'added') return t.queueAdded;
    if (kind === 'similar') return t.queueSimilar;
    return source ? t.queueNextFrom.replace('{source}', () => source) : t.upNext;
  };
  const known = queue.reduce((sum, x) => sum + (x.durationSec || 0), 0);
  const unknown = queue.some((x) => !x.durationSec);
  const summary = [
    tracksLabel(queue.length, t),
    known ? fmtTotal(known) + (unknown ? '+' : '') : '',
  ].filter(Boolean);

  const menu: PopoverItem[] = [];
  if (onSave && queue.length) menu.push({ key: 'save', label: t.queueSave, onSelect: onSave });
  if (onRemovePlayed && queueIndex > 0)
    menu.push({ key: 'played', label: t.queueRemovePlayed, onSelect: onRemovePlayed });
  if (onSort && !sortProgress && queue.length - queueIndex > 2) {
    if (tempoSort)
      menu.push({
        key: 'tempo',
        section: t.queueSort,
        label: t.queueSortTempo,
        onSelect: () => onSort('tempo'),
      });
    menu.push({
      key: 'genre',
      section: t.queueSort,
      label: t.queueSortGenre,
      onSelect: () => onSort('genre'),
    });
  }

  return (
    <>
      <button
        type="button"
        className="queue-drawer-backdrop"
        aria-label={t.closeQueue}
        onClick={onClose}
      />
      <aside className="queue-drawer" aria-label={t.openQueue}>
        <div className="queue-drawer-head">
          <div className="queue-drawer-title">
            <h3>{t.openQueue}</h3>
            {sortProgress ? (
              <span className="queue-drawer-summary" role="status">
                {t.queueSortProgress
                  .replace('{done}', String(sortProgress.done))
                  .replace('{total}', String(sortProgress.total))}
              </span>
            ) : (
              queue.length > 0 && (
                <span className="queue-drawer-summary">{summary.join(' • ')}</span>
              )
            )}
          </div>
          <div className="queue-drawer-head-actions">
            {queue.length > 1 && onClearQueue && (
              <button
                type="button"
                className="queue-clear-btn"
                onClick={onClearQueue}
                title={t.clearQueue}
              >
                {t.clearQueue}
              </button>
            )}
            {menu.length > 0 && (
              <PopoverMenu
                ariaLabel={t.more}
                triggerClassName="queue-drawer-more"
                trigger={<MoreHorizontal size={18} />}
                items={menu}
              />
            )}
            <button
              type="button"
              className="queue-drawer-close"
              aria-label={t.closeQueue}
              onClick={onClose}
            >
              <X size={20} />
            </button>
          </div>
        </div>
        {onTuneRadio && <RadioChips radio={radio} label={t.radioTune} onTune={onTuneRadio} />}
        {queue.length > 1 && onReorder && <p className="queue-drawer-hint">{t.queueDragHint}</p>}
        <div
          ref={setListRef}
          className={`queue-drawer-list${moving ? ' is-reordering' : ''}`}
          role="list"
          onClickCapture={sel.onClickCapture}
        >
          {queue.length === 0 ? (
            <div className="up-next-empty">{t.upNextEmpty}</div>
          ) : (
            <>
              {win.padTop > 0 && (
                <div
                  data-vspacer=""
                  aria-hidden="true"
                  style={{ height: win.padTop, flexShrink: 0 }}
                />
              )}
              {queue.slice(win.start, win.end).map((track, i) => {
                const idx = win.start + i;
                const section = sections.find((s) => s.at === idx);
                return (
                  <Fragment key={`${track.id}-${idx}`}>
                    {section && (
                      <div data-vheader="" role="presentation" className="queue-section">
                        {sectionTitle(section.kind)}
                      </div>
                    )}
                    <div
                      data-reorder={idx}
                      role="listitem"
                      className={[
                        'up-next-item queue-drawer-item',
                        idx === queueIndex ? 'active' : '',
                        rowClass(idx),
                      ]
                        .filter(Boolean)
                        .join(' ')}
                      onKeyDown={(e) => {
                        if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
                        // także na krańcu listy, inaczej ↑/↓ trafia do globalnego skrótu głośności
                        e.preventDefault();
                        const to = e.key === 'ArrowUp' ? idx - 1 : idx + 1;
                        if (to < 0 || to >= queue.length) return;
                        if (!e.altKey) {
                          listRef.current
                            ?.querySelector<HTMLElement>(
                              `[data-reorder="${to}"] .queue-drawer-select`
                            )
                            ?.focus();
                          return;
                        }
                        if (!onReorder) return;
                        focusAfterMove.current = to;
                        onReorder(idx, to);
                      }}
                    >
                      {onReorder && queue.length > 1 && (
                        <span
                          className="queue-drag-handle"
                          title={t.queueDragHandle}
                          aria-label={t.queueDragHandle}
                          {...grab(idx)}
                        >
                          <GripVertical size={16} />
                        </span>
                      )}
                      <button
                        type="button"
                        className="queue-drawer-select"
                        data-ctx-track={ctxTrackAttr(track)}
                        {...sel.row(idx)}
                        onClick={() => onSelectTrack(idx, track)}
                      >
                        <img
                          loading="lazy"
                          decoding="async"
                          alt=""
                          className="up-next-cover"
                          draggable={false}
                          {...coverAttrs(track, 'thumb')}
                        />
                        <div className="up-next-meta">
                          <span className="up-next-title" title={track.title}>
                            {track.title}
                          </span>
                          <span className="up-next-artist" title={track.artist}>
                            <SuggestedBadge on={track.suggested} />
                            <ExplicitBadge on={track.explicit} />
                            {track.artist}
                          </span>
                        </div>
                      </button>
                      {onRemoveTrack && (
                        <button
                          type="button"
                          className="queue-remove-btn"
                          aria-label={t.removeFromQueue}
                          title={t.removeFromQueue}
                          onClick={(e) => {
                            e.stopPropagation();
                            onRemoveTrack(idx);
                          }}
                        >
                          <Trash2 size={14} />
                        </button>
                      )}
                    </div>
                  </Fragment>
                );
              })}
              {win.padBottom > 0 && (
                <div
                  data-vspacer=""
                  aria-hidden="true"
                  style={{ height: win.padBottom, flexShrink: 0 }}
                />
              )}
            </>
          )}
        </div>
        <SelectionBar
          sel={sel}
          inline
          inQueue
          remove={
            onRemoveTrack && {
              label: t.removeFromQueue,
              run: (_, indices) => onRemoveTrack(indices),
            }
          }
        />
        <div className="queue-drawer-foot">
          <FlagRow flag={autoplaySimilar} label={t.queueAutoplay} desc={t.queueAutoplayDesc} />
        </div>
      </aside>
    </>
  );
});
