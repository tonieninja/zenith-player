import { Pause, Play } from 'lucide-react';
import { toggleNowPlaying, useNowPlaying } from '../../utils/nowPlaying';

export function NowPlayingBars({ paused }: { paused: boolean }) {
  return (
    <span className="np-bars" data-paused={paused || undefined} aria-hidden>
      <i />
      <i />
      <i />
    </span>
  );
}

export function NowPlayingIcon({
  state,
  size,
}: {
  state: 'playing' | 'paused' | null;
  size: number;
}) {
  if (!state) return <Play size={size} fill="currentColor" />;
  const Icon = state === 'playing' ? Pause : Play;
  return (
    <>
      <NowPlayingBars paused={state === 'paused'} />
      <Icon className="np-hover" size={size} fill="currentColor" />
    </>
  );
}

export function RowPlayIcon({ id }: { id: string }) {
  const state = useNowPlaying(id);
  return (
    <div
      className={'search-result-play-icon' + (state ? ' is-current' : '')}
      onClick={
        state
          ? (e) => {
              e.stopPropagation();
              toggleNowPlaying();
            }
          : undefined
      }
    >
      <NowPlayingIcon state={state} size={14} />
    </div>
  );
}
