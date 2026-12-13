import { Fragment, useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Pin, ThumbsUp } from 'lucide-react';
import { parseClock } from '../../audio/songTweaks';
import { translations, type Language } from '../../i18n';
import { isYouTubeVideoId } from '../../utils/covers';
import { LoadMoreSentinel } from '../feed/LoadMoreSentinel';

interface Comment {
  id: string;
  author: string;
  avatar: string;
  text: string;
  when: string;
  likes: string;
  replies: string;
  thread: string | null;
  pinned: boolean;
  byCreator: boolean;
}

interface Page {
  count: string | null;
  sorts: string[];
  comments: Comment[];
  next: string | null;
  note: string | null;
}

// dłuższy komentarz zająłby cały panel, więc zaczyna zwinięty
const LONG = 320;
const CLOCK = /(?<![\d:])(\d{1,2}(?::\d{2}){1,2})(?![\d:])/;

type Shared = { id: string; lang: Language; duration: number; onSeek: (t: number) => void };

const ask = (id: string, lang: Language, token: string | null) =>
  invoke<Page>('track_comments', { videoId: id, token, lang });

function Text({ text, duration, onSeek }: { text: string } & Pick<Shared, 'duration' | 'onSeek'>) {
  // split z grupą oddaje na nieparzystych miejscach same czasy
  return text.split(CLOCK).map((part, i) => {
    const t = i % 2 ? parseClock(part) : null;
    return t !== null && t < duration ? (
      <button key={i} type="button" className="link-btn comment-time" onClick={() => onSeek(t)}>
        {part}
      </button>
    ) : (
      <Fragment key={i}>{part}</Fragment>
    );
  });
}

function CommentItem({ c, ...shared }: { c: Comment } & Shared) {
  const t = translations[shared.lang];
  const [open, setOpen] = useState(false);
  const [replies, setReplies] = useState<Page | null>(null);
  const [state, setState] = useState<'idle' | 'loading' | 'failed'>('idle');
  const load = (token: string) => {
    setState('loading');
    ask(shared.id, shared.lang, token).then(
      (p) => {
        setReplies((had) => ({ ...p, comments: [...(had?.comments ?? []), ...p.comments] }));
        setState('idle');
      },
      () => setState('failed')
    );
  };
  const more = replies ? replies.next : c.thread;
  return (
    <article className="comment">
      <img
        className="comment-avatar"
        src={c.avatar}
        alt=""
        loading="lazy"
        referrerPolicy="no-referrer"
      />
      <div className="comment-body">
        <header className="comment-head">
          <strong className={c.byCreator ? 'is-creator' : undefined}>{c.author}</strong>
          <span>{c.when}</span>
          {c.pinned && <Pin size={12} aria-label={t.commentsPinned} />}
        </header>
        <p className="comment-text">
          <Text
            text={open || c.text.length <= LONG ? c.text : `${c.text.slice(0, LONG).trimEnd()}…`}
            duration={shared.duration}
            onSeek={shared.onSeek}
          />
        </p>
        <footer className="comment-foot">
          {c.likes && c.likes !== '0' && (
            <span>
              <ThumbsUp size={12} aria-hidden="true" /> {c.likes}
            </span>
          )}
          {c.text.length > LONG && (
            <button type="button" className="link-btn" onClick={() => setOpen(!open)}>
              {open ? t.less : t.more}
            </button>
          )}
          {replies ? (
            <button type="button" className="link-btn" onClick={() => setReplies(null)}>
              {t.commentsHide}
            </button>
          ) : (
            c.thread && (
              <button
                type="button"
                className="link-btn"
                disabled={state === 'loading'}
                onClick={() => load(c.thread!)}
              >
                {state === 'failed' ? t.retry : t.commentsReplies.replace('{n}', () => c.replies)}
              </button>
            )
          )}
        </footer>
        {replies?.comments.map((r) => (
          <CommentItem key={r.id} c={r} {...shared} />
        ))}
        {replies && more && (
          <button
            type="button"
            className="link-btn comment-more"
            disabled={state === 'loading'}
            onClick={() => load(more)}
          >
            {state === 'failed' ? t.retry : t.commentsMore}
          </button>
        )}
      </div>
    </article>
  );
}

/** Komentarze spod filmu na YouTube; czas w treści przewija utwór. */
export function Comments(props: Shared) {
  const { id, lang } = props;
  const t = translations[lang];
  const known = isYouTubeVideoId(id);
  const [page, setPage] = useState<Page | null>(null);
  const [sort, setSort] = useState(0);
  const [failed, setFailed] = useState(false);
  const busy = useRef(false);
  const run = useRef(0);

  const load = useCallback(
    (token: string | null, add = false) => {
      const at = ++run.current;
      busy.current = true;
      setFailed(false);
      void ask(id, lang, token)
        .then(
          (p) => {
            if (at !== run.current) return;
            // kolejne strony nie niosą nagłówka z liczbą i kolejnością
            setPage((had) =>
              had
                ? {
                    ...p,
                    count: p.count ?? had.count,
                    sorts: p.sorts.length ? p.sorts : had.sorts,
                    comments: add ? [...had.comments, ...p.comments] : p.comments,
                  }
                : p
            );
          },
          () => at === run.current && setFailed(true)
        )
        .finally(() => {
          if (at === run.current) busy.current = false;
        });
    },
    [id, lang]
  );
  useEffect(() => {
    setPage(null);
    setSort(0);
    if (known) load(null);
  }, [known, load]);

  const next = page?.next;
  const more = useCallback(() => {
    if (next && !busy.current) load(next, true);
  }, [next, load]);

  const empty = !known || (page && !page.comments.length);
  return (
    <div className="related-panel comments">
      {page && page.sorts.length > 1 && (
        <div className="comments-top">
          <span>{page.count}</span>
          {[t.commentsTop, t.commentsNew].map((label, i) => (
            <button
              key={label}
              type="button"
              className="link-btn"
              aria-pressed={sort === i}
              onClick={() => {
                setSort(i);
                load(page.sorts[i]);
              }}
            >
              {label}
            </button>
          ))}
        </div>
      )}
      {empty && <div className="up-next-empty">{page?.note ?? t.commentsNone}</div>}
      {known && !page && !failed && <div className="up-next-empty">{t.pmLoading}</div>}
      {page?.comments.map((c) => (
        <CommentItem key={c.id} c={c} {...props} />
      ))}
      {failed ? (
        <div className="up-next-empty">
          <p>{t.loadFailed}</p>
          <button
            type="button"
            className="primary-action-btn"
            onClick={() => load(next ?? null, !!next)}
          >
            {t.retry}
          </button>
        </div>
      ) : (
        next && <LoadMoreSentinel onVisible={more} tick={page!.comments.length} />
      )}
    </div>
  );
}
