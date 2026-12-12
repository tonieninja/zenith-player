import { useState, useSyncExternalStore } from 'react';
import { createPortal } from 'react-dom';
import { ListPlus, ListVideo, Trash2, X } from 'lucide-react';
import type { Track } from '../../api/youtube';
import type { Selection } from '../../hooks/useSelection';
import { isYouTubeVideoId } from '../../utils/covers';
import { lastFirst, lastPlaylist, rememberPlaylist } from '../../utils/lastPlaylist';
import { listActions, subscribeListActions } from '../../utils/listActions';
import { PopoverMenu } from './PopoverMenu';
import './SelectionBar.css';

export type RowsRemoval = {
  label: string;
  run: (tracks: Track[], indices: number[]) => Promise<unknown> | void;
};

/** Pasek akcji zaznaczonych utworów; bez `inline` pływa nad treścią okna. */
export function SelectionBar({
  sel,
  remove,
  inline,
  inQueue,
  onAdded,
}: {
  sel: Selection;
  remove?: RowsRemoval;
  inline?: boolean;
  inQueue?: boolean;
  onAdded?: () => void;
}) {
  const actions = useSyncExternalStore(subscribeListActions, listActions);
  const [busy, setBusy] = useState(false);
  const [last, setLast] = useState(lastPlaylist);
  const { tracks, indices, clear, all } = sel;
  if (!tracks.length || !actions) return null;
  const { t, enqueue, targets, refresh } = actions;
  const count = t.pmSelected.replace('{n}', String(tracks.length));
  const online = tracks.some((x) => isYouTubeVideoId(x.id));

  const run = async (job: () => Promise<unknown> | void) => {
    setBusy(true);
    try {
      if ((await job()) !== false) clear();
    } finally {
      setBusy(false);
    }
  };

  const bar = (
    <div
      className={'selection-bar' + (inline ? ' is-inline' : '')}
      role="toolbar"
      aria-label={count}
      aria-busy={busy}
      data-testid="selection-bar"
    >
      <button
        type="button"
        className="selection-btn"
        aria-label={t.pmClearSelection}
        title={`${t.pmClearSelection} (Esc)`}
        onClick={clear}
      >
        <X size={16} />
      </button>
      <span className="selection-count" role="status">
        {count}
      </span>
      <button type="button" className="selection-btn" title="Ctrl+A" onClick={all}>
        {t.pmSelectAll}
      </button>
      {!inQueue && (
        <button
          type="button"
          className="selection-btn"
          disabled={busy}
          onClick={() => {
            enqueue(tracks);
            clear();
          }}
        >
          <ListVideo size={14} /> {t.ctxAddToQueue}
        </button>
      )}
      <PopoverMenu
        align="left"
        ariaLabel={t.pmAddTo}
        triggerClassName="selection-btn"
        trigger={
          <>
            <ListPlus size={14} /> {t.ctxAddToPlaylist}
          </>
        }
        onOpen={() => {
          setLast(lastPlaylist());
          refresh();
        }}
        items={lastFirst(
          targets.filter((x) => online || !x.online),
          last,
          (x) => x.key,
          (x) => x.section
        ).map((x) => ({
          key: x.key,
          section: x.section,
          label: x.label,
          disabled: busy,
          onSelect: () =>
            void run(async () => {
              const ok = await x.add(tracks);
              if (ok) {
                rememberPlaylist(x.key);
                onAdded?.();
              }
              return ok;
            }),
        }))}
      />
      {remove && (
        <button
          type="button"
          className="selection-btn is-danger"
          disabled={busy}
          onClick={() => void run(() => remove.run(tracks, indices))}
        >
          <Trash2 size={14} /> {remove.label}
        </button>
      )}
    </div>
  );
  const area = inline ? null : document.querySelector('.content-area');
  return area ? createPortal(bar, area) : bar;
}
