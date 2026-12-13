import { GripVertical } from 'lucide-react';
import { memo } from 'react';
import type { PlaylistEntry } from '../../api/playlistManager';
import type { ReorderHandlers } from '../../hooks/useReorder';
import { fmtDur } from './format';
import { PmCover } from './PmCover';

export type PmRowActions = {
  play: (i: number) => void;
  toggle: (key: string) => void;
};

export const PmTrackRow = memo(function PmTrackRow({
  entry: e,
  index: i,
  rowKey,
  selected,
  dragClass,
  grab,
  canDrag,
  actions,
}: {
  entry: PlaylistEntry;
  index: number;
  rowKey: string;
  selected: boolean;
  dragClass: string;
  grab: (i: number) => ReorderHandlers;
  canDrag: boolean;
  actions: PmRowActions;
}) {
  return (
    <div
      className={`pm-track ${selected ? 'sel' : ''} ${dragClass}`}
      data-reorder={i}
      onDoubleClick={() => actions.play(i)}
    >
      {canDrag && (
        <span className="pm-grip" aria-hidden {...grab(i)}>
          <GripVertical size={15} />
        </span>
      )}
      <input
        type="checkbox"
        aria-label={e.title}
        checked={selected}
        onChange={() => actions.toggle(rowKey)}
      />
      <span className="pm-track-n">{i + 1}</span>
      <PmCover className="pm-track-cover" src={e.cover} seed={e.title} size={14} />
      <span className="pm-track-text">
        <span className="pm-track-title">{e.title}</span>
        <span className="pm-track-artist">{e.artist}</span>
      </span>
      <span className="pm-track-album">{e.album}</span>
      <span className="pm-track-dur">{fmtDur(e.durationSec)}</span>
    </div>
  );
});
