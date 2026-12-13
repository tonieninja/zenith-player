import type { ReactNode } from 'react';
import {
  chooseMatch,
  dropTransfer,
  finishReview,
  pauseTransfer,
  runTransfer,
  songsOf,
  takeFirst,
  useTransfer,
  type Transfer,
} from '../../api/transfer';
import type { Track } from '../../api/youtube';
import { errorText, type Strings } from '../../i18n';
import { coverAttrs } from '../../utils/covers';
import { formatTime } from '../../utils/playback';
import { ArmedButton } from '../ui/ArmedButton';
import { fill } from './format';

const length = (sec?: number | null) => (sec ? formatTime(sec) : '');

/** Postęp przenoszenia, wybór niepewnych utworów i podsumowanie. */
export function TransferView({
  t,
  job,
  onClose,
}: {
  t: Strings;
  job: Transfer;
  onClose: () => void;
}) {
  const { running, error } = useTransfer();
  const { songs, lists, phase } = job;
  const cancel = (
    <ArmedButton
      label={t.moveCancel}
      armedLabel={t.confirmClick}
      onConfirm={() => void dropTransfer()}
    />
  );

  if (phase === 'done') {
    const rows = lists.map((l) => ({
      name: l.name,
      moved: songsOf(job, l).length - (l.failed ?? 0),
      total: l.songs.length,
    }));
    const missing = songs.filter((s) => !s.hit);
    return (
      <>
        <p role="status">
          {fill(t.moveDone, {
            moved: songs.length - missing.length,
            total: songs.length,
          })}
        </p>
        {job.note && <p className="pm-hint">{job.note}</p>}
        <ul className="move-picks">
          {rows.map((r, i) => (
            <li key={i}>
              <span>{r.name}</span>
              <small>
                {r.moved} / {r.total}
              </small>
            </li>
          ))}
        </ul>
        {missing.length > 0 && (
          <div className="pm-unmatched">
            <span>{t.pmSpotifyNotOnYtm}</span>
            <ul>
              {missing.map((s, i) => (
                <li key={i}>
                  {s.title} <em>{s.artist}</em>
                </li>
              ))}
            </ul>
          </div>
        )}
        <div className="pm-dialog-actions">
          <button
            type="button"
            className="pm-btn pm-btn-accent"
            onClick={() => {
              void dropTransfer();
              onClose();
            }}
          >
            {t.moveFinish}
          </button>
        </div>
      </>
    );
  }

  if (phase === 'review') {
    const doubts = songs.filter((s) => s.options);
    const choice = (i: number, hit: Track | null, label: ReactNode) => (
      <label key={hit?.id ?? ''}>
        <input
          type="radio"
          name={`move-${i}`}
          checked={doubts[i].hit?.id === hit?.id}
          onChange={() => void chooseMatch(doubts[i], hit)}
        />
        {label}
      </label>
    );
    return (
      <>
        <p className="pm-hint">{t.moveReview}</p>
        <div className="move-doubts">
          {doubts.map((s, i) => (
            <fieldset key={i}>
              <legend>
                {s.title} <em>{s.artist}</em> <small>{length(s.durationSec)}</small>
              </legend>
              {s.options!.map((o) =>
                choice(
                  i,
                  o,
                  <>
                    <img alt="" loading="lazy" decoding="async" {...coverAttrs(o, 'thumb')} />
                    <span>
                      {o.title} <em>{o.artist}</em>
                    </span>
                    <small>{length(o.durationSec)}</small>
                  </>
                )
              )}
              {choice(i, null, <span>{t.moveSkip}</span>)}
            </fieldset>
          ))}
        </div>
        <div className="pm-dialog-actions">
          {cancel}
          <button type="button" className="pm-btn" onClick={() => void takeFirst()}>
            {t.moveTakeFirst}
          </button>
          <button
            type="button"
            className="pm-btn pm-btn-accent"
            disabled={running}
            onClick={() => void finishReview()}
          >
            {t.moveSave}
          </button>
        </div>
      </>
    );
  }

  const matching = phase === 'matching';
  const searched = songs.filter((s) => s.hit !== undefined);
  const done = matching ? searched.length : lists.reduce((n, l) => n + (l.saved ?? 0), 0);
  const total = matching ? songs.length : lists.reduce((n, l) => n + songsOf(job, l).length, 0);
  return (
    <>
      <div className="pm-progress">
        <div style={{ width: `${(done / Math.max(1, total)) * 100}%` }} />
        <span>{fill(matching ? t.pmSpotifyFinding : t.moveSaving, { done, total })}</span>
      </div>
      {matching && (
        <p className="pm-hint">
          {fill(t.moveCounts, {
            check: searched.filter((s) => s.options).length,
            missing: searched.filter((s) => !s.hit && !s.options).length,
          })}
        </p>
      )}
      <p className="pm-hint">{running ? t.moveBackground : t.movePaused}</p>
      {!!error && !running && (
        <p className="pm-error" role="alert">
          {fill(t.moveFailed, { err: errorText(t, error) })}
        </p>
      )}
      <div className="pm-dialog-actions">
        {cancel}
        {running ? (
          <button type="button" className="pm-btn" onClick={() => void pauseTransfer()}>
            {t.movePause}
          </button>
        ) : (
          <button type="button" className="pm-btn pm-btn-accent" onClick={() => void runTransfer()}>
            {t.moveContinue}
          </button>
        )}
      </div>
    </>
  );
}
