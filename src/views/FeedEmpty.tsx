import { FAVORITES_ID, FOR_YOU_ID } from '../app/shared';
import type { Browse } from '../app/useBrowse';
import type { FeedState } from '../app/useFeedState';
import type { HomeFeed } from '../app/useHome';
import type { Navigation } from '../app/useNavigation';
import type { Language, Strings } from '../i18n';
import { browseIdFromMood, browseMoodId, isBrowseMood } from '../utils/tracks';

interface FeedEmptyProps {
  feeds: FeedState;
  lang: Language;
  t: Strings;
  nav: Navigation;
  handleSearch: (rawQuery: string, language?: Language) => void;
  home: HomeFeed;
  browse: Browse;
}

export function FeedEmpty({ feeds, lang, t, nav, handleSearch, home, browse }: FeedEmptyProps) {
  const { activeTab, lastCollectionRef, openDownloads } = nav;
  const { activeMood, browseEmptyKind, browseTitle, searchFailed, searchQuery } = feeds;
  const { openForYou, loadExplore, openCollectionPage, openBrowsePage, openMoodById } = browse;
  const { loadHome } = home;

  return activeTab === 'mood' && activeMood === FOR_YOU_ID ? (
    <div className="empty-state-message">
      <h2>{t.forYouEmptyTitle}</h2>
      <p>{t.forYouEmptyDesc}</p>
      <button type="button" className="primary-action-btn empty-state-retry" onClick={openForYou}>
        {t.retry}
      </button>
    </div>
  ) : activeTab === 'mood' && activeMood === FAVORITES_ID ? (
    <div className="empty-state-message">
      <h2>{t.favsEmptyTitle}</h2>
      <p>{t.favsEmptyDesc}</p>
    </div>
  ) : activeTab === 'mood' && browseEmptyKind === 'episodes' ? (
    <div className="empty-state-message">
      {browseTitle && <span className="empty-state-eyebrow">{browseTitle}</span>}
      <h2>{t.episodesEmptyTitle}</h2>
      <p>{t.episodesEmptyDesc}</p>
    </div>
  ) : activeTab === 'mood' && browseEmptyKind === 'collection' ? (
    <div className="empty-state-message">
      {browseTitle && <span className="empty-state-eyebrow">{browseTitle}</span>}
      <h2>{t.collectionEmptyTitle}</h2>
      <p>{t.collectionEmptyDesc}</p>
    </div>
  ) : activeTab === 'search' && !searchFailed ? (
    <div className="empty-state-message">
      <h2>{t.noResults}</h2>
      <p>{t.noResultsDesc}</p>
    </div>
  ) : (
    <div className="empty-state-message">
      <h2>{t.feedLoadFailedTitle}</h2>
      <p>{activeTab === 'search' ? t.searchFailed : t.feedLoadFailedDesc}</p>
      <button
        type="button"
        className="primary-action-btn empty-state-retry"
        onClick={() => {
          const lastCollection = lastCollectionRef.current;
          if (activeTab === 'search') handleSearch(searchQuery);
          else if (activeTab === 'explore') loadExplore(lang);
          else if (
            activeTab === 'mood' &&
            lastCollection &&
            activeMood === browseMoodId(lastCollection.id)
          ) {
            void openCollectionPage(lastCollection);
          } else if (activeTab === 'mood' && isBrowseMood(activeMood)) {
            const id = browseIdFromMood(activeMood);
            if (id) {
              openBrowsePage({
                id,
                type: 'artist',
                title: browseTitle || '',
                artist: '',
                cover: '',
              });
            }
          } else if (activeTab === 'mood' && activeMood) {
            openMoodById(activeMood, browseTitle ?? undefined);
          } else loadHome(lang);
        }}
      >
        {t.retry}
      </button>
      <button type="button" className="empty-state-link" onClick={openDownloads}>
        {t.openDownloads}
      </button>
    </div>
  );
}
