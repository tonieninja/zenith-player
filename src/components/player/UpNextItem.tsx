import { memo } from 'react';
import { Play } from 'lucide-react';
import type { Track } from '../../api/youtube';
import { coverAttrs } from '../../utils/covers';
import { formatTime } from '../../utils/playback';
import { ctxTrackAttr } from '../../utils/tracks';
import { ExplicitBadge, SuggestedBadge } from '../ui/ExplicitBadge';

/** Wiersz z „Następne” i „Powiązane”. */
export const UpNextItem = memo(function UpNextItem({
  track,
  index,
  onPlay,
}: {
  track: Track;
  index: number;
  onPlay: (index: number) => void;
}) {
  const opens = track.type === 'artist' || track.type === 'profile';
  return (
    <button
      type="button"
      className={`up-next-item${opens ? ' is-round' : ''}`}
      data-ctx-track={ctxTrackAttr(track)}
      onClick={() => onPlay(index)}
    >
      <span className="up-next-art">
        <img
          loading="lazy"
          decoding="async"
          alt=""
          className="up-next-cover"
          {...coverAttrs(track, 'thumb')}
        />
        {!opens && <Play size={18} fill="currentColor" className="up-next-play" aria-hidden />}
      </span>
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
      {!!track.durationSec && <span className="up-next-time">{formatTime(track.durationSec)}</span>}
    </button>
  );
});
