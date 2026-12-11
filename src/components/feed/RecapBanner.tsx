import { useEffect, useMemo, useState } from 'react';
import './RecapBanner.css';
import { ChartColumn, X } from 'lucide-react';
import { getRecap, recapBanner } from '../../api/recap';
import { translations, type Language } from '../../i18n';

const HIDDEN_KEY = 'zenith_recap_banner_hidden';
const fill = (s: string, v: Record<string, string | number>) =>
  s.replace(/\{(\w+)\}/g, (_, k: string) => String(v[k] ?? ''));

/** Grudzień i styczeń: zaproszenie do podsumowania roku, póki słuchacz go nie schowa. */
export function RecapBanner({ lang, onOpen }: { lang: Language; onOpen: () => void }) {
  const t = translations[lang];
  const num = useMemo(() => new Intl.NumberFormat(lang), [lang]);
  const banner = recapBanner();
  const [hidden, setHidden] = useState(
    () => !banner || localStorage.getItem(HIDDEN_KEY) === String(banner.year)
  );
  const [stats, setStats] = useState<{ minutes: number; artist: string } | null>(null);

  const period = banner?.period;
  useEffect(() => {
    if (hidden || !period) return;
    let live = true;
    getRecap(period).then(
      (r) => {
        if (live && r.plays > 0)
          setStats({ minutes: r.minutes, artist: r.topArtists[0]?.name ?? '' });
      },
      () => undefined
    );
    return () => {
      live = false;
    };
  }, [hidden, period]);

  if (hidden || !banner || !stats) return null;
  const hide = () => {
    localStorage.setItem(HIDDEN_KEY, String(banner.year));
    setHidden(true);
  };
  return (
    <section className="recap-banner" aria-label={fill(t.recapYour, { year: banner.year })}>
      <ChartColumn size={28} aria-hidden="true" className="recap-banner-icon" />
      <button type="button" className="recap-banner-main" onClick={onOpen}>
        <strong>{fill(t.recapYour, { year: banner.year })}</strong>
        <span>
          {stats.artist
            ? fill(t.recapBannerSub, { n: num.format(stats.minutes), artist: stats.artist })
            : fill(t.recapMin, { n: num.format(stats.minutes) })}
        </span>
      </button>
      <button type="button" className="recap-banner-open" onClick={onOpen}>
        {t.recapBannerOpen}
      </button>
      <button
        type="button"
        className="recap-banner-hide"
        aria-label={t.recapBannerHide}
        title={t.recapBannerHide}
        onClick={hide}
      >
        <X size={16} aria-hidden="true" />
      </button>
    </section>
  );
}
