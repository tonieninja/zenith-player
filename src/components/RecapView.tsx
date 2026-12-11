import { useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Copy, ListPlus } from 'lucide-react';
import type { Track } from '../api/youtube';
import {
  defaultRecapPeriod,
  getRecap,
  recapYear,
  type Recap,
  type RecapPeriod,
} from '../api/recap';
import { createWithTracks } from '../api/playlistManager';
import { addToCollection } from '../api/library';
import { translations, type Language } from '../i18n';
import { coverAttrs, isYouTubeVideoId } from '../utils/covers';
import { generateRecapCard } from '../utils/recapCard';
import { copyPngToClipboard } from '../plugins/shareCard';
import { pushToast } from './Toast';
import './RecapView.css';

const PERIODS: RecapPeriod[] = ['year', 'days30', 'lastYear', 'all'];
const fill = (s: string, v: Record<string, string | number>) =>
  s.replace(/\{(\w+)\}/g, (_, k: string) => String(v[k] ?? ''));

const SHOWN_TRACKS = 5;

export function RecapView({
  lang,
  authed,
  onPlay,
  onSaved,
}: {
  lang: Language;
  // bez konta YouTube Music top 50 trafia do kolekcji w Mojej bibliotece
  authed: boolean;
  onPlay: (track: Track, list: Track[]) => void;
  onSaved?: () => void;
}) {
  const t = translations[lang];
  const [period, setPeriod] = useState<RecapPeriod>(() => defaultRecapPeriod());
  const [busy, setBusy] = useState<'card' | 'save' | null>(null);
  const [data, setData] = useState<Recap | null>(null);
  // rok w nagłówku i nazwie playlisty liczony z chwili pobrania, nie z bieżącego renderu po północy
  const [asOf, setAsOf] = useState(() => new Date());
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let live = true;
    setData(null);
    setFailed(false);
    const now = new Date();
    getRecap(period, now).then(
      (r) => {
        if (!live) return;
        setAsOf(now);
        setData(r);
      },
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
  // odsłuchy ze starego importu Last.fm nie mają id, więc nie da się ich zagrać ani zapisać
  const top = (data?.topTracks ?? []).filter((x) => x.id);
  const tracks: Track[] = top.map((x) => ({
    id: x.id,
    type: 'track',
    title: x.title,
    artist: x.artist,
    cover: '',
  }));
  const shown = tracks.slice(0, SHOWN_TRACKS);
  // playlista YouTube przyjmie tylko filmy YouTube, kolekcja w bibliotece także pliki lokalne
  const toSave = authed ? tracks.filter((x) => isYouTubeVideoId(x.id)) : tracks;
  const peak = Math.max(1, ...(data?.hours ?? [0]));
  const year = recapYear(period, asOf);
  const heading = year ? fill(t.recapYour, { year }) : labels[period];

  const copyCard = async () => {
    if (!data || busy) return;
    setBusy('card');
    try {
      const blob = await generateRecapCard(
        data,
        {
          title: heading,
          minutes: t.recapMinutes,
          plays: t.recapPlays,
          artists: t.recapArtists,
          streak: t.recapStreak,
          topArtists: t.recapTopArtists,
          topTracks: t.recapTopTracks,
        },
        (n) => num.format(n)
      );
      const ok = await copyPngToClipboard(blob);
      pushToast(ok ? t.recapCardCopied : t.recapCardFailed, ok ? 'success' : 'error');
    } catch {
      pushToast(t.recapCardFailed, 'error');
    } finally {
      setBusy(null);
    }
  };

  const saveTop = async () => {
    if (!data || busy || !toSave.length) return;
    setBusy('save');
    const name = fill(t.recapPlaylistName, { n: toSave.length, period: year ?? labels[period] });
    try {
      if (authed) {
        await createWithTracks(
          name,
          '',
          'PRIVATE',
          toSave.map((x) => x.id),
          lang
        );
      } else {
        const id = await invoke<number>('lib_collection_save', { id: null, name, folder: '' });
        for (const tr of toSave) await addToCollection(id, tr);
      }
      pushToast(fill(t.recapSaved, { name }), 'success');
      onSaved?.();
    } catch {
      pushToast(t.recapSaveFailed, 'error');
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="recap-view">
      <header className="recap-head">
        <h1>{heading}</h1>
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
          <div className="recap-actions">
            <button
              type="button"
              className="mood-chip"
              disabled={busy !== null}
              onClick={() => void copyCard()}
            >
              <Copy size={15} aria-hidden="true" /> {t.recapCopyCard}
            </button>
            <button
              type="button"
              className="mood-chip"
              disabled={busy !== null || !toSave.length}
              onClick={() => void saveTop()}
            >
              <ListPlus size={15} aria-hidden="true" /> {fill(t.recapSaveTop, { n: toSave.length })}
            </button>
          </div>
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
                {shown.map((tr, i) => (
                  <li key={`${tr.id}-${i}`}>
                    <button type="button" className="recap-track" onClick={() => onPlay(tr, shown)}>
                      <img alt="" loading="lazy" decoding="async" {...coverAttrs(tr, 'thumb')} />
                      <span className="recap-list-name">
                        {tr.title}
                        <em>{tr.artist}</em>
                      </span>
                      <span className="recap-list-meta">×{num.format(top[i].plays)}</span>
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
