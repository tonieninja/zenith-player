import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { Loader2, Plus, RotateCw } from 'lucide-react';
import { playlistSuggestions, type Track } from '../../api/youtube';
import { currentLang, currentT } from '../../i18n';
import { coverAttrs } from '../../utils/covers';
import { formatTime } from '../../utils/playback';
import { ctxTrackAttr } from '../../utils/tracks';
import { ExplicitBadge } from '../ui/ExplicitBadge';
import { RowPlayIcon } from '../ui/NowPlayingMark';
import { LoadMoreSentinel } from './LoadMoreSentinel';

/** Utwory podpowiadane przez YouTube do własnej playlisty; pytamy dopiero, gdy koniec listy jest blisko. */
export function PlaylistSuggestions({
  token,
  items,
  keep,
  currentId,
  onItemClick,
  onAdd,
}: {
  token: string;
  items: Track[];
  keep: (track: Track) => boolean;
  currentId?: string;
  onItemClick: (track: Track, sectionTitle?: string, sectionItems?: Track[]) => void;
  onAdd: (track: Track) => Promise<boolean>;
}) {
  const t = currentT();
  const titleId = useId();
  const [page, setPage] = useState<{ tracks: Track[]; next: string | null } | null>(null);
  const [state, setState] = useState<'idle' | 'loading' | 'failed'>('idle');
  const [adding, setAdding] = useState<string | null>(null);
  const busy = useRef(false);

  const load = useCallback((from: string) => {
    if (busy.current) return;
    busy.current = true;
    setState('loading');
    playlistSuggestions(from, currentLang())
      .then(
        (p) => {
          setPage(p);
          setState('idle');
        },
        () => setState('failed')
      )
      .finally(() => (busy.current = false));
  }, []);
  const loadFirst = useCallback(() => load(token), [load, token]);

  const has = new Set(items.map((i) => i.id));
  const rows = page?.tracks.filter((x) => !has.has(x.id) && keep(x)) ?? [];
  // po dodaniu wszystkich z porcji przychodzi następna; pusta porcja z YouTube kończy temat
  const spent = !!page?.tracks.length && !rows.length;
  const next = page?.next;
  useEffect(() => {
    if (spent && next) load(next);
  }, [spent, next, load]);

  if (!page && state === 'idle') return <LoadMoreSentinel onVisible={loadFirst} tick={0} />;
  if (page && !rows.length && state === 'idle') return null;

  const add = async (track: Track) => {
    setAdding(track.id);
    await onAdd(track);
    setAdding(null);
  };

  return (
    <section
      className="suggest-shelf"
      aria-labelledby={titleId}
      aria-busy={state === 'loading'}
      data-testid="playlist-suggestions"
    >
      <header className="suggest-head">
        <div>
          <h2 id={titleId}>{t.suggestTitle}</h2>
          <p>{t.suggestHint}</p>
        </div>
        {(next || state === 'failed') && (
          <button
            type="button"
            className="np-cancel-btn"
            disabled={state === 'loading'}
            onClick={() => load(next ?? token)}
          >
            {state === 'loading' ? (
              <Loader2 size={16} className="spin-icon" aria-hidden />
            ) : (
              <RotateCw size={16} aria-hidden />
            )}
            {state === 'failed' ? t.retry : t.suggestMore}
          </button>
        )}
      </header>
      {state === 'failed' && (
        <p className="suggest-note" role="status">
          {t.suggestFailed}
        </p>
      )}
      {!page && state === 'loading' && <Loader2 size={24} className="spin-icon suggest-spin" />}
      {rows.map((x) => (
        <div key={x.id} className="suggest-row">
          <button
            type="button"
            className={
              'search-result-row artist-song-row collection-row' +
              (x.id === currentId ? ' is-current' : '')
            }
            aria-current={x.id === currentId ? 'true' : undefined}
            data-ctx-track={ctxTrackAttr(x)}
            onClick={() => onItemClick(x, t.suggestTitle, rows)}
          >
            <div className="search-result-cover-wrap artist-song-cover">
              <img
                alt=""
                className="search-result-cover"
                loading="lazy"
                decoding="async"
                {...coverAttrs(x, 'thumb')}
              />
              <RowPlayIcon id={x.id} />
            </div>
            <div className="search-result-meta">
              <span className="search-result-title">{x.title}</span>
              <span className="search-result-artist">
                <ExplicitBadge on={x.explicit} />
                {x.artist}
              </span>
            </div>
            {x.album && <span className="collection-row-album">{x.album}</span>}
            {!!x.durationSec && (
              <span className="artist-song-duration">{formatTime(x.durationSec)}</span>
            )}
          </button>
          <button
            type="button"
            className="np-cancel-btn"
            aria-label={`${t.baAdd}: ${x.title}`}
            disabled={adding !== null}
            onClick={() => void add(x)}
          >
            {adding === x.id ? (
              <Loader2 size={16} className="spin-icon" aria-hidden />
            ) : (
              <Plus size={16} aria-hidden />
            )}
            {t.baAdd}
          </button>
        </div>
      ))}
    </section>
  );
}
