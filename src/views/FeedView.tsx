import { useCallback, useMemo } from 'react';
import { Loader2 } from 'lucide-react';
import {
  getArtistPage,
  isLoggedIn,
  moreBrowseId,
  prefetchPlaylist,
  type Section,
  SessionExpiredError,
  setSaved,
  type Track,
} from '../api/youtube';
import { FOR_YOU_ID } from '../app/shared';
import type { Account } from '../app/useAccount';
import type { Dialogs } from '../app/useDialogs';
import type { Browse } from '../app/useBrowse';
import type { FeedState } from '../app/useFeedState';
import type { HomeFeed } from '../app/useHome';
import type { LibraryActions } from '../app/useLibrary';
import type { LibraryState } from '../app/useLibraryState';
import type { Navigation } from '../app/useNavigation';
import type { OpenedCollectionState } from '../app/useOpenedCollection';
import type { PlayerState } from '../app/usePlayerState';
import type { PlayItems } from '../app/usePlayItems';
import type { QueueView } from '../app/useQueueActions';
import type { ShownFeeds } from '../app/useShownFeeds';
import type { TrackFilterState } from '../app/useTrackFilter';
import { ArtistSkeleton, ArtistView } from '../components/feed/ArtistView';
import { ChartsView } from '../components/feed/ChartsView';
import { CollectionView } from '../components/feed/CollectionView';
import { QuickPicks, SectionRow } from '../components/feed/FeedCarousel';
import { LoadMoreSentinel } from '../components/feed/LoadMoreSentinel';
import { MoodChips } from '../components/feed/MoodChips';
import { MoodsGenresView } from '../components/feed/MoodsGenresView';
import { NewReleasesView } from '../components/feed/NewReleasesView';
import { RecapBanner } from '../components/feed/RecapBanner';
import { ExploreView, FeedHero, FeedSkeleton } from '../components/FeedUI';
import { SearchResults } from '../components/search/SearchResults';
import { pushToast } from '../components/Toast';
import { type Language, type Strings, translations } from '../i18n';
import { isAlbumCollectionId } from '../plugins/crossfade';
import { filterSections } from '../plugins/hiddenTracks';
import type { ViewTab } from '../types/views';
import { isShelfHidden, QUICK_PICKS_SHELF, stableOrderSections } from '../utils/feed';
import { saveAsGuest } from '../utils/guestLibrary';
import { browseIdFromMood, isBrowseMood, itemClickPlan, trackTypeLabel } from '../utils/tracks';
import { FeedEmpty } from './FeedEmpty';

// widoki, które same układają swoje półki
const OWN_LAYOUT = new Set<ViewTab>([
  'explore',
  'moods_genres',
  'new_releases',
  'charts',
  'search',
]);

interface FeedViewProps {
  feeds: FeedState;
  player: PlayerState;
  dialogs: Dialogs;
  library: LibraryState;
  hasTaste: boolean;
  lang: Language;
  t: Strings;
  filter: TrackFilterState;
  nav: Navigation;
  openNewReleases: () => void;
  handleSearch: (rawQuery: string, language?: Language) => void;
  home: HomeFeed;
  browse: Browse;
  libraryActions: LibraryActions;
  account: Account;
  playItems: PlayItems;
  shown: ShownFeeds;
  opened: OpenedCollectionState;
  queueView: QueueView;
}

export function FeedView({
  feeds,
  player,
  dialogs,
  library,
  hasTaste,
  lang,
  t,
  filter,
  nav,
  openNewReleases,
  handleSearch,
  home,
  browse,
  libraryActions,
  account,
  playItems,
  shown,
  opened,
  queueView,
}: FeedViewProps) {
  const { navigateTo, activeTab } = nav;
  const { handleLogin } = account;
  const { setSessionExpired } = library;
  const { loadUserPlaylists } = libraryActions;
  const { openCollectionPage, openBrowsePage, loadMood } = browse;
  const { keepTrack } = filter;
  const { handleItemClick, playArtistItem, playArtist, showArtistSongs } = playItems;
  const {
    shownHome,
    shownSections,
    showFeedSkeleton,
    tabHasFeedContent,
    forYouHero,
    playForYouHero,
    homeHeroTrack,
    playHomeHero,
    shownQuickPicks,
    shownExplore,
  } = shown;
  const {
    hiddenShelves,
    activeMood,
    homeChips,
    browseTitle,
    sections,
    searchQuery,
    searchChips,
    artistPage,
    homeHasMore,
    homeMoreTick,
    homeMore,
  } = feeds;
  const { hideShelf, loadHomeNext } = home;
  const {
    artistHeader,
    collectionPage,
    shownCollectionItems,
    keepInCollection,
    playCollectionPage,
    playCollectionRadio,
    collectionRemoval,
    ownPlaylist,
    addSuggested,
  } = opened;
  const { currentTrack } = player;
  const { queueCollection } = queueView;
  const openMoodsGenres = useCallback(() => navigateTo('moods_genres'), [navigateTo]);
  const openCharts = useCallback(() => navigateTo('charts'), [navigateTo]);

  const saveToLibrary = useCallback(
    async (id: string, on: boolean, item: Track) => {
      const L = translations[lang];
      if (!(await isLoggedIn())) {
        saveAsGuest(id, on ? item : null);
        if (on)
          pushToast(L.guestLibrary, 'success', 5000, {
            label: L.signIn,
            labelKey: 'signIn',
            onClick: () => void handleLogin(),
          });
        return;
      }
      try {
        await setSaved(id, on, lang);
      } catch (e) {
        const expired = e instanceof SessionExpiredError;
        if (expired) setSessionExpired(true);
        pushToast(expired ? L.sessionExpired : L.pmActionFailed, 'error');
        return;
      }
      // albumy i wykonawcy nie mają miejsca na pasku bocznym, playlista tak
      if (id.startsWith('PL') || id.startsWith('RD')) void loadUserPlaylists();
    },
    [lang, loadUserPlaylists, handleLogin, setSessionExpired]
  );

  // tylko strony z cache (album, playlista, wykonawca); strumień utworu po samym najechaniu zjadałby limit
  const prefetchItem = useCallback(
    (item: Track) => {
      if (item.type === 'artist' && item.id.startsWith('UC')) {
        void getArtistPage(item.id, lang).catch(() => undefined);
      } else if (itemClickPlan(item, true).kind === 'play-collection') {
        prefetchPlaylist(item.id, lang);
      }
    },
    [lang]
  );

  const openShelfMore = useCallback(
    (section: Section) => {
      if (!section.more) return;
      // „Więcej” przy polecanych playlistach prowadzi do siatki nastrojów, którą Zenith ma jako osobny widok
      if (section.more.browseId === 'FEmusic_moods_and_genres') {
        openMoodsGenres();
        return;
      }
      const { browseId } = section.more;
      // playlista z „Więcej” (np. „Teledyski”) ładuje się bez params, które dotyczą widoku kanału
      const isList = browseId.startsWith('VL');
      const id = isList ? browseId : moreBrowseId(section.more);
      const target: Track = { id, type: 'playlist', title: section.title, artist: '', cover: '' };
      if (isList) void openCollectionPage(target);
      else openBrowsePage(target);
    },
    [openMoodsGenres, openCollectionPage, openBrowsePage]
  );

  const keepShelves = useCallback(
    (list: Section[]) => filterSections(list, keepTrack),
    [keepTrack]
  );
  const renderShelf = useCallback(
    (section: Section, idx: number) => (
      <SectionRow
        key={`${section.title}-${idx}`}
        section={section}
        sectionIndex={idx}
        onItemClick={handleItemClick}
        onItemHover={prefetchItem}
        onMore={openShelfMore}
      />
    ),
    [handleItemClick, prefetchItem, openShelfMore]
  );

  const sectionRows = useMemo(() => {
    const home = activeTab === 'home';
    const shown = home ? shownHome.filter((s) => !isShelfHidden(hiddenShelves, s)) : shownSections;
    return stableOrderSections(shown).map((section, idx) => (
      <SectionRow
        key={`${section.title}-${idx}`}
        section={section}
        sectionIndex={idx}
        onItemClick={handleItemClick}
        onItemHover={prefetchItem}
        onMore={openShelfMore}
        onHide={home ? hideShelf : undefined}
      />
    ));
  }, [
    activeTab,
    shownHome,
    shownSections,
    handleItemClick,
    prefetchItem,
    hiddenShelves,
    openShelfMore,
    hideShelf,
  ]);
  return showFeedSkeleton ? (
    activeTab === 'mood' && browseIdFromMood(activeMood)?.startsWith('UC') ? (
      <ArtistSkeleton />
    ) : (
      <FeedSkeleton
        variant={
          activeTab === 'home' || activeTab === 'explore' || activeTab === 'search'
            ? activeTab
            : 'mood'
        }
      />
    )
  ) : !tabHasFeedContent ? (
    <FeedEmpty
      feeds={feeds}
      lang={lang}
      t={t}
      nav={nav}
      handleSearch={handleSearch}
      home={home}
      browse={browse}
    />
  ) : (
    <>
      {(activeTab === 'home' ||
        (activeTab === 'mood' && !isBrowseMood(activeMood) && activeMood !== FOR_YOU_ID)) && (
        <MoodChips
          chips={homeChips}
          activeCategory={activeMood}
          activeTitle={browseTitle}
          onCategoryClick={loadMood}
          onMore={openMoodsGenres}
          lang={lang}
          t={t}
        />
      )}
      {activeTab === 'mood' && browseTitle && !isBrowseMood(activeMood) && (
        <h1 className="moods-genres-heading">{browseTitle}</h1>
      )}
      {activeTab === 'mood' &&
        browseTitle &&
        !artistHeader &&
        !collectionPage &&
        isBrowseMood(activeMood) &&
        sections[0]?.title !== browseTitle && (
          <h1 className="library-section-title">{browseTitle}</h1>
        )}

      {forYouHero && (
        <FeedHero
          track={forYouHero}
          eyebrow={sections[0].title}
          playLabel={t.play}
          onPlay={playForYouHero}
        />
      )}

      {activeTab === 'home' && hasTaste && (
        <RecapBanner lang={lang} onOpen={() => navigateTo('recap')} />
      )}

      {activeTab === 'home' && homeHeroTrack && (
        <FeedHero
          track={homeHeroTrack}
          eyebrow={t.featured}
          playLabel={t.play}
          onPlay={playHomeHero}
        />
      )}

      {activeTab === 'home' && (
        <QuickPicks
          tracks={hiddenShelves[QUICK_PICKS_SHELF] ? [] : shownQuickPicks}
          onItemClick={handleItemClick}
          onHide={hideShelf}
          t={t}
        />
      )}

      {activeTab === 'search' && (
        <SearchResults
          key={searchQuery}
          query={searchQuery}
          lang={lang}
          t={t}
          sections={shownSections}
          chips={searchChips}
          keep={keepTrack}
          onItemClick={handleItemClick}
          onPlayArtist={playArtistItem}
          onHover={prefetchItem}
        />
      )}

      {activeTab === 'explore' && (
        <ExploreView
          sections={shownExplore}
          onItemClick={handleItemClick}
          onNavigateNew={openNewReleases}
          onNavigateCharts={openCharts}
          onNavigateMoods={openMoodsGenres}
          t={t}
          lang={lang}
          renderSection={renderShelf}
        />
      )}

      {activeTab === 'new_releases' && (
        <NewReleasesView t={t} lang={lang} filter={keepShelves} renderSection={renderShelf} />
      )}

      {activeTab === 'charts' && (
        <ChartsView
          t={t}
          lang={lang}
          filter={keepShelves}
          onItemClick={handleItemClick}
          renderSection={renderShelf}
        />
      )}

      {activeTab === 'moods_genres' && (
        <MoodsGenresView onCategoryClick={loadMood} t={t} lang={lang} />
      )}

      {artistHeader && artistPage ? (
        <div className="sections-container">
          <ArtistView
            avatar={artistPage.avatar}
            header={artistHeader}
            sections={shownSections}
            onItemClick={handleItemClick}
            onPlay={playArtist}
            onShowAll={showArtistSongs}
            onRadioMany={() =>
              dialogs.setRadioSeeds([{ ...artistPage.avatar, title: artistHeader.name }])
            }
            onMore={openShelfMore}
            onSave={(id, on) =>
              saveToLibrary(id, on, {
                ...artistPage.avatar,
                id,
                type: 'artist',
                title: artistHeader.name || artistPage.avatar.title,
              })
            }
            t={t}
          />
        </div>
      ) : collectionPage ? (
        <div className="sections-container">
          <CollectionView
            key={collectionPage.collection.id}
            collection={collectionPage.collection}
            kind={trackTypeLabel(collectionPage.collection, t)}
            allItems={collectionPage.items}
            items={shownCollectionItems}
            keep={keepInCollection}
            album={
              collectionPage.collection.type === 'album' ||
              isAlbumCollectionId(collectionPage.collection.id)
            }
            currentId={currentTrack?.id}
            onItemClick={handleItemClick}
            onPlay={playCollectionPage}
            onSave={(id, on) => saveToLibrary(id, on, collectionPage.collection)}
            onQueue={queueCollection}
            onRadio={playCollectionRadio}
            remove={collectionRemoval}
            onAdd={ownPlaylist ? addSuggested : undefined}
            t={t}
          />
        </div>
      ) : (
        !OWN_LAYOUT.has(activeTab) && (
          <div className="sections-container">
            {sectionRows}
            {activeTab === 'home' && homeHasMore && (
              <>
                <LoadMoreSentinel onVisible={loadHomeNext} tick={homeMoreTick} />
                <div className="feed-load-more" role="status">
                  {homeMore === 'loading' ? (
                    <Loader2 size={24} className="spin-icon" aria-label={t.loadingMore} />
                  ) : (
                    homeMore === 'error' && (
                      <button type="button" className="primary-action-btn" onClick={loadHomeNext}>
                        {t.retry}
                      </button>
                    )
                  )}
                </div>
              </>
            )}
          </div>
        )
      )}
    </>
  );
}
