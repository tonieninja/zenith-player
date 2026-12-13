import { Fragment } from 'react';
import { parseClock } from '../../audio/songTweaks';

const CLOCK = /(?<![\d:])(\d{1,2}(?::\d{2}){1,2})(?![\d:])/;

/** Tekst, w którym czas „1:23” przewija utwór. */
export function TimedText({
  text,
  duration,
  onSeek,
}: {
  text: string;
  duration: number;
  onSeek: (t: number) => void;
}) {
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
