import { memo, useMemo } from 'react';
import { heatPath, type Marks } from '../../audio/marks';

/** Kreski rozdziałów i wykres „najczęściej odtwarzane”, który widać po najechaniu na pasek. */
export const ProgressMarks = memo(function ProgressMarks({
  marks,
  duration,
}: {
  marks: Marks;
  duration: number;
}) {
  const path = useMemo(() => heatPath(marks.heat, duration), [marks, duration]);
  return (
    <>
      {path && (
        <svg className="progress-heat" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden>
          <path d={path} />
        </svg>
      )}
      {marks.chapters
        .filter((c) => c.t > 0 && c.t < duration)
        .map((c) => (
          <i key={c.t} className="chapter-tick" style={{ left: `${(c.t / duration) * 100}%` }} />
        ))}
    </>
  );
});
