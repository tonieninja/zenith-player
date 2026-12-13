import { memo, useEffect, useState, type ReactNode } from 'react';
import { getCharts, type ChartsPage, type Section, type Track } from '../../api/youtube';
import type { Language } from '../../i18n';
import { ExploreTrendingShelf, FeedSkeleton } from '../FeedUI';
import { Select } from '../ui/Select';

const WORLD = 'ZZ';

// wybrany kraj i jego strona zostają na czas działania aplikacji, żeby powrót z playlisty nic nie gubił
let last: { lang: Language; page: ChartsPage } | null = null;
let picked = '';

export const ChartsView = memo(function ChartsView({
  t,
  lang,
  filter,
  onItemClick,
  renderSection,
}: {
  t: Record<string, string>;
  lang: Language;
  filter: (sections: Section[]) => Section[];
  onItemClick: (t: Track, st?: string, si?: Track[]) => void;
  renderSection: (section: Section, index: number) => ReactNode;
}) {
  const [country, setCountry] = useState(picked);
  const [page, setPage] = useState(last?.lang === lang ? last.page : null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let alive = true;
    getCharts(lang, country).then(
      (p) => {
        last = { lang, page: p };
        if (alive) setPage(p);
      },
      () => alive && setFailed(true)
    );
    return () => {
      alive = false;
    };
  }, [lang, country, attempt]);

  const names = new Intl.DisplayNames(lang, { type: 'region' });
  const nameOf = (c: string) => (c === WORLD ? t.chartsWorld : (names.of(c) ?? c));
  const pick = (code: string) => {
    picked = code;
    setFailed(false);
    setCountry(code);
  };
  const loading = !page || (!!country && page.country !== country);

  return (
    <div className="explore-view-wrapper" data-testid="charts">
      <div className="page-head">
        <h2 className="moods-genres-heading">{t.charts}</h2>
        {page && (
          <Select
            value={country || page.country}
            ariaLabel={t.country}
            options={[
              ...page.countries.filter((c) => c === WORLD),
              ...page.countries
                .filter((c) => c !== WORLD)
                .sort((a, b) => nameOf(a).localeCompare(nameOf(b), lang)),
            ].map((c) => ({ value: c, label: nameOf(c) }))}
            onChange={pick}
          />
        )}
      </div>
      {failed ? (
        <div className="empty-state-message" role="status">
          <p>{t.chartsFailed}</p>
          <button
            type="button"
            className="primary-action-btn empty-state-retry"
            onClick={() => {
              setFailed(false);
              setAttempt((n) => n + 1);
            }}
          >
            {t.retry}
          </button>
        </div>
      ) : (
        <div
          className={'sections-container' + (page && loading ? ' is-stale' : '')}
          aria-busy={loading}
        >
          {page ? (
            filter(page.sections).map((s, i) =>
              i === 0 && s.items[0]?.type === 'track' ? (
                <ExploreTrendingShelf key={s.title} section={s} onItemClick={onItemClick} />
              ) : (
                renderSection(s, i)
              )
            )
          ) : (
            <FeedSkeleton variant="shelves" />
          )}
        </div>
      )}
    </div>
  );
});
