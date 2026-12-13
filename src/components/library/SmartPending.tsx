import { useCallback, useEffect, useRef, useState } from 'react';
import { type QueueSortBy, readFeel } from '../../api/feel';
import { pendingTracks, refreshShelf } from '../../api/library';
import type { Track } from '../../api/youtube';
import { useLatest } from '../../hooks/useLatest';
import type { Strings } from '../../i18n';
import type { SmartRule } from '../../utils/smartRule';

/** Reguła z tempem albo gatunkiem zna tylko utwory już sprawdzone; resztę sprawdza się tutaj. */
export function SmartPending({
  id,
  rule,
  start,
  t,
}: {
  id: number;
  rule: SmartRule;
  /** Reguła zapisana przed chwilą sprawdza sama, bo inaczej nowa lista byłaby pusta. */
  start: boolean;
  t: Strings;
}) {
  const [pending, setPending] = useState<Track[]>([]);
  const [checking, setChecking] = useState<{ done: number; total: number } | null>(null);
  const runRef = useRef(0);
  const stop = useCallback(() => {
    runRef.current++;
    setChecking(null);
  }, []);
  const check = async (part: Track[]) => {
    const run = ++runRef.current;
    const stopped = () => run !== runRef.current;
    const want: QueueSortBy[] = rule.bpm ? ['tempo'] : [];
    if (rule.genre) want.push('genre');
    let done = 0;
    setChecking({ done, total: part.length });
    const step = () => {
      if (stopped()) return;
      setChecking({ done: ++done, total: part.length });
      if (done % 5 === 0) void refreshShelf();
    };
    await readFeel(part, want, step, stopped);
    if (stopped()) return;
    setChecking(null);
    void refreshShelf();
    setPending(await pendingTracks(id));
  };
  const checkRef = useLatest(check);
  const startRef = useLatest(start);
  useEffect(() => {
    let gone = false;
    void pendingTracks(id).then((l) => {
      if (gone) return;
      setPending(l);
      if (startRef.current && l.length) void checkRef.current(l);
    });
    return () => {
      gone = true;
      stop();
    };
  }, [id, checkRef, startRef, stop]);

  if (!pending.length && !checking) return null;
  return (
    <div className="library-bar" role="status">
      <span>
        {checking
          ? t.queueSortProgress
              .replace('{done}', String(checking.done))
              .replace('{total}', String(checking.total))
          : t.smartPending.replace('{n}', String(pending.length))}
      </span>
      <button
        type="button"
        className="np-cancel-btn"
        title={checking ? undefined : t.smartCheckNote}
        onClick={() => {
          if (!checking) return void check(pending);
          stop();
          void refreshShelf();
          void pendingTracks(id).then(setPending);
        }}
      >
        {checking ? t.smartStop : t.smartCheck}
      </button>
    </div>
  );
}
