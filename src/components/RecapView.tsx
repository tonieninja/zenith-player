import { useEffect, useMemo, useState } from 'react';
import type { Track } from '../api/youtube';
import { getRecap, type Recap, type RecapPeriod } from '../api/recap';
import { translations, type Language } from '../i18n';
import { coverAttrs } from '../utils/covers';
import './RecapView.css';

const PERIODS: RecapPeriod[] = ['year', 'days30', 'lastYear', 'all'];
const fill = (s: string, v: Record<string, string | number>) =>
  s.replace(/\{(\w+)\}/g, (_, k: string) => String(v[k] ?? ''));

export function RecapView({
  lang,
  onPlay,
}: {
  lang: Language;
  onPlay: (track: Track, list: Track[]) => void;
}) {
  const t = translations[lang];
  const [period, setPeriod] = useState<RecapPeriod>('year');
  const [data, setData] = useState<Recap | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let live = true;
    setData(null);
    setFailed(false);
    getRecap(period).then(
      (r) => live && setData(r),
      () => live && setFailed(true)
    );
    return () => {
      live = false;
    };
  }, [period]);

  const num = useMemo(() => new Intl.NumberFormat(lang), [lang]);
  const day = useMemo(
    () => new Intl.DateTimeFormat(lang, { day: 'numeric', month: 'long', year: 'numeric' }),
    [lang]
  );
  const labels: Record<RecapPeriod, string> = {
    year: t.recapYear,
    days30: t.recap30,
    lastYear: t.recapLastYear,
    all: t.recapAll,
  };
  const tracks: Track[] = (data?.topTracks ?? []).map((x) => ({
    id: x.id,
    type: 'track',
    title: x.title,
    artist: x.artist,
    cover: '',
  }));
  const peak = Math.max(1, ...(data?.hours ?? [0]));

  return (
    <div className="recap-view">
      <header className="recap-head">
        <h1>{t.recapTitle}</h1>
        <div className="recap-periods" role="group" aria-label={t.recapTitle}>
          {PERIODS.map((p) => (
            <button
              key={p}
              type="button"
              className="mood-chip"
              aria-pressed={p === period}
              onClick={() => setPeriod(p)}
            >
              {labels[p]}
            </button>
          ))}
        </div>
      </header>

      {failed ? (
        <p className="recap-note">{t.recapFailed}</p>
      ) : !data ? (
        <p className="recap-note">{t.recapLoading}</p>
      ) : data.plays === 0 ? (
        <p className="recap-note">{t.recapEmpty}</p>
      ) : (
        <>
          <section className="recap-tiles">
            <div className="recap-tile recap-tile-hero">
              <span className="recap-value">{num.format(data.minutes)}</span>
              <span className="recap-label">{t.recapMinutes}</span>
            </div>
            {(
              [
                [data.plays, t.recapPlays],
                [data.artists, t.recapArtists],
                [data.tracks, t.recapTracks],
                ...(data.newArtists !== null ? [[data.newArtists, t.recapNewArtists]] : []),
                [data.streak, t.recapStreak],
              ] as [number, string][]
            ).map(([v, label]) => (
              <div className="recap-tile" key={label}>
                <span className="recap-value">{num.format(v)}</span>
                <span className="recap-label">{label}</span>
              </div>
            ))}
            {data.busiestDay && (
              <div className="recap-tile">
                <span className="recap-value recap-value-small">
                  {day.format(new Date(`${data.busiestDay.date}T12:00:00`))}
                </span>
                <span className="recap-label">
                  {t.recapBusiestDay} ·{' '}
                  {fill(t.recapMin, { n: num.format(data.busiestDay.minutes) })}
                </span>
              </div>
            )}
          </section>

          <div className="recap-columns">
            <section className="recap-card">
              <h2>{t.recapTopArtists}</h2>
              <ol className="recap-list">
                {data.topArtists.map((a) => (
                  <li key={a.name}>
                    <span className="recap-list-name">{a.name}</span>
                    <span className="recap-list-meta">
                      {fill(t.recapMin, { n: num.format(a.minutes) })}
                    </span>
                  </li>
                ))}
              </ol>
            </section>
            <section className="recap-card">
              <h2>{t.recapTopTracks}</h2>
              <ol className="recap-list">
                {tracks.map((tr, i) => (
                  <li key={`${tr.id}-${i}`}>
                    <button
                      type="button"
                      className="recap-track"
                      onClick={() => onPlay(tr, tracks)}
                    >
                      <img alt="" loading="lazy" decoding="async" {...coverAttrs(tr, 'thumb')} />
                      <span className="recap-list-name">
                        {tr.title}
                        <em>{tr.artist}</em>
                      </span>
                      <span className="recap-list-meta">
                        ×{num.format(data.topTracks[i].plays)}
                      </span>
                    </button>
                  </li>
                ))}
              </ol>
            </section>
          </div>

          <section className="recap-card">
            <h2>{t.recapHours}</h2>
            <div className="recap-hours" aria-hidden="true">
              {data.hours.map((m, h) => (
                <div
                  key={h}
                  className="recap-bar"
                  data-tip={fill(t.recapHourTip, { hour: `${h}:00`, n: num.format(m) })}
                >
                  <span style={{ height: `${(m / peak) * 100}%` }} />
                </div>
              ))}
            </div>
            <div className="recap-axis" aria-hidden="true">
              {[0, 6, 12, 18].map((h) => (
                <span key={h} style={{ left: `${(h / 24) * 100}%` }}>
                  {h}:00
                </span>
              ))}
            </div>
            <table className="sr-only">
              <caption>{t.recapHours}</caption>
              <tbody>
                {data.hours.map((m, h) => (
                  <tr key={h}>
                    <th scope="row">{h}:00</th>
                    <td>{fill(t.recapMin, { n: m })}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </section>
        </>
      )}
    </div>
  );
}
