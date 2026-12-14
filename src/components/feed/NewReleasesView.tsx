import { memo, useEffect, useState, type ReactNode } from 'react';
import { listen } from '@tauri-apps/api/event';
import { Bell, BellRing } from 'lucide-react';
import { getNewReleases, type Section } from '../../api/youtube';
import type { Language } from '../../i18n';
import { FeedSkeleton } from '../FeedUI';
import {
  canNotify,
  checkReleases,
  followArtists,
  listReleases,
  releaseCard,
  releaseNotify,
  type Release,
} from '../../utils/releases';

// powrót z albumu ma od razu pokazać to samo, bez pustej strony i skoku przewinięcia
let last: { lang: Language; page: Section[]; own: Release[] } | null = null;

type Follow = 'checking' | 'none' | 'done' | 'failed';

export const NewReleasesView = memo(function NewReleasesView({
  t,
  lang,
  filter,
  renderSection,
}: {
  t: Record<string, string>;
  lang: Language;
  filter: (sections: Section[]) => Section[];
  renderSection: (section: Section, index: number) => ReactNode;
}) {
  const kept = last?.lang === lang ? last : null;
  const [page, setPage] = useState<Section[] | null>(kept?.page ?? null);
  const [own, setOwn] = useState<Release[]>(kept?.own ?? []);
  const [follow, setFollow] = useState<Follow>('checking');
  const notify = releaseNotify.useValue();

  useEffect(() => {
    let alive = true;
    void getNewReleases(lang).then((p) => alive && setPage(p));
    const show = () =>
      listReleases().then(
        (list) => alive && setOwn(list),
        () => undefined
      );
    // każdy sprawdzony wykonawca odświeża listę, więc przy setkach obserwowanych premiery przychodzą po kolei
    const off = listen('zenith-releases', () => void show());
    void (async () => {
      const n = await followArtists(lang);
      await show();
      if (n) await checkReleases();
      await show();
      if (alive) setFollow(n ? 'done' : 'none');
    })().catch(() => alive && setFollow('failed'));
    return () => {
      alive = false;
      void off.then((stop) => stop());
    };
  }, [lang]);

  useEffect(() => {
    if (page?.length) last = { lang, page, own };
  }, [lang, page, own]);

  const mine = { title: t.releasesFollowed, items: own.map((r) => releaseCard(r, lang)) };
  const shown = own.length ? filter([mine])[0] : undefined;
  const status = {
    checking: t.releasesChecking,
    none: t.releasesNone,
    done: shown ? '' : t.releasesNothing,
    failed: shown ? '' : t.releasesFailed,
  }[follow];

  return (
    <div className="explore-view-wrapper" data-testid="new-releases">
      <div className="page-head">
        <h1 className="moods-genres-heading">{t.newReleases}</h1>
        {canNotify() && (
          <button
            type="button"
            className="explore-nav-btn"
            aria-pressed={notify}
            title={t.releaseNotifyDesc}
            onClick={() => releaseNotify.set(!notify)}
          >
            {notify ? <BellRing size={16} /> : <Bell size={16} />}
            {t.releaseNotify}
          </button>
        )}
      </div>
      <div className="sections-container">
        {shown ? (
          renderSection(shown, 0)
        ) : (
          <div className="yt-section-head">
            <h2 className="yt-section-title">{t.releasesFollowed}</h2>
          </div>
        )}
        <p className="page-note" role="status">
          {status}
        </p>
        {page ? (
          filter(page).map((s, i) => renderSection(s, i + 1))
        ) : (
          <FeedSkeleton variant="shelves" />
        )}
      </div>
    </div>
  );
});
