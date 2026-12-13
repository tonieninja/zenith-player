import { type Dispatch, type SetStateAction, useCallback, useEffect, useRef } from 'react';
import { flushSync } from 'react-dom';
import {
  clearHomeBrowseCache,
  getExplore,
  getHomeFeed,
  getHomeNextPage,
  homeFeedKey,
  type Section,
  type Track,
} from '../api/youtube';
import { pushToast } from '../components/Toast';
import { useLatest } from '../hooks/useLatest';
import { type Language, loadLanguage, type Strings, translations } from '../i18n';
import { pluginManager } from '../plugins';
import { discoverSection, peekDiscoverSection } from '../plugins/discover';
import {
  clearHomeSnapshot,
  hiddenShelfEntry,
  loadHomeSnapshot,
  saveHiddenShelves,
  saveHomeSnapshot,
  shelfKey,
  stableOrderSections,
  upsertSections,
} from '../utils/feed';
import type { FeedState } from './useFeedState';
import type { Navigation } from './useNavigation';

interface HomeDeps {
  feeds: FeedState;
  lang: Language;
  setLang: Dispatch<SetStateAction<Language>>;
  t: Strings;
  prefetchStream: (track: Track | undefined) => void;
  nav: Navigation;
}

export function useHome({ feeds, lang, setLang, t, prefetchStream, nav }: HomeDeps) {
  const {
    homeSections,
    quickPicks,
    feedSeqRef,
    setHomeSections,
    setQuickPicks,
    setHomeChips,
    setHomeMore,
    setHomeHasMore,
    setHomeMoreTick,
    setFeedTabLoading,
    setSearchQuery,
    setActiveMood,
    setBrowseEmptyKind,
    setExploreSections,
    hiddenShelves,
    setHiddenShelves,
    homeChips,
  } = feeds;
  const { navigateTo } = nav;

  // klucz (język i stan logowania) Głównej z sieci; pusty, gdy widać migawkę albo nic
  const homeKeyRef = useRef('');
  const quickFromCacheRef = useRef(false);
  const homeEmptyRef = useLatest(homeSections.length === 0 && quickPicks.length === 0);

  const showCachedHome = useCallback(
    async (language: Language, seq: number) => {
      const snap = loadHomeSnapshot(await homeFeedKey(language).catch(() => ''));
      // sieć mogła odpowiedzieć szybciej niż odczyt ciasteczek
      if (!snap || seq !== feedSeqRef.current.home || homeKeyRef.current) return;
      quickFromCacheRef.current = snap.quickPicks.length > 0;
      setHomeSections(snap.sections);
      setQuickPicks(snap.quickPicks);
      setHomeChips(snap.chips);
    },
    [feedSeqRef, setHomeChips, setHomeSections, setQuickPicks]
  );

  const homeMoreBusyRef = useRef(false);
  const homeMoreFailsRef = useRef(0);
  const loadHomeNext = useCallback(() => {
    if (homeMoreBusyRef.current) return;
    homeMoreBusyRef.current = true;
    setHomeMore('loading');
    getHomeNextPage(lang)
      .then((page) => {
        homeMoreFailsRef.current = 0;
        if (page.key !== homeKeyRef.current) return;
        if (page.quickPicks.length) {
          const stale = quickFromCacheRef.current;
          quickFromCacheRef.current = false;
          const box = document.querySelector<HTMLElement>('.content-area .sections-container');
          const scroller = box?.closest<HTMLElement>('.content-scrollable');
          const before = box?.getBoundingClientRect().top ?? 0;
          flushSync(() =>
            setQuickPicks((prev) => (prev.length && !stale ? prev : page.quickPicks))
          );
          // wiersz wstawiony nad widokiem; Chromium sam trzyma treść w miejscu, WebKit nie ma zakotwiczenia
          const shift = (box?.getBoundingClientRect().top ?? 0) - before;
          if (scroller && shift && before < scroller.getBoundingClientRect().top) {
            scroller.scrollBy(0, shift);
          }
        }
        if (page.sections.length) {
          setHomeSections((cur) => upsertSections(cur, stableOrderSections(page.sections)));
        }
        setHomeHasMore(page.more);
      })
      .then(
        () => {
          homeMoreBusyRef.current = false;
          setHomeMore('idle');
          setHomeMoreTick((n) => n + 1);
        },
        () => {
          homeMoreBusyRef.current = false;
          setHomeMore('error');
          const fails = ++homeMoreFailsRef.current;
          // obserwator ponowiłby od razu, a sieci po błędzie zwykle trzeba chwili
          window.setTimeout(
            () => setHomeMoreTick((n) => n + 1),
            Math.min(30_000, 1000 * 2 ** fails)
          );
        }
      );
  }, [lang, setHomeHasMore, setHomeMore, setHomeMoreTick, setHomeSections, setQuickPicks]);

  const loadHome = useCallback(
    (language: Language = lang, navigate = true) => {
      const dataSeq = ++feedSeqRef.current.home;
      setFeedTabLoading('home', true);
      if (navigate) {
        navigateTo('home');
        setSearchQuery('');
        setActiveMood(null);
        setBrowseEmptyKind(null);
      }
      if (homeEmptyRef.current) void showCachedHome(language, dataSeq);
      const safety = window.setTimeout(() => {
        if (dataSeq === feedSeqRef.current.home) setFeedTabLoading('home', false);
      }, 8000);
      getHomeFeed(language)
        .then((feed) => {
          if (dataSeq !== feedSeqRef.current.home) return;
          // pusta odpowiedź to zwykle brak sieci: zostaje to, co już widać, choćby migawka
          if (!feed.sections.length && !feed.quickPicks.length) return;
          const fresh = feed.key !== homeKeyRef.current;
          homeKeyRef.current = feed.key;
          const base = stableOrderSections(feed.sections);
          const row = pluginManager.isEnabled('discover') ? peekDiscoverSection(language) : null;
          setHomeSections((cur) => {
            if (fresh) return row ? [...base.slice(0, 2), row, ...base.slice(2)] : base;
            const next = upsertSections(cur, base);
            return row && !next.some((s) => s.title === row.title) ? [...next, row] : next;
          });
          if (row === undefined) {
            void discoverSection(language, translations[language].discoverRow).then((r) => {
              if (!r || homeKeyRef.current !== feed.key) return;
              // na końcu, żeby wiersz policzony po kilku sekundach nie przesunął tego, na co ktoś patrzy
              setHomeSections((cur) => (cur.some((s) => s.title === r.title) ? cur : [...cur, r]));
            });
          }
          if (feed.quickPicks.length || !quickFromCacheRef.current) {
            quickFromCacheRef.current = false;
            setQuickPicks((prev) => (feed.quickPicks.length || fresh ? feed.quickPicks : prev));
          } else if (feed.more) {
            // Szybki wybór gościa przychodzi z kontynuacją, a wysoki wiersz z migawki odsuwa strażnika z widoku
            loadHomeNext();
          }
          setHomeChips(feed.chips);
          setHomeHasMore(feed.more);
          [...feed.quickPicks, ...base.flatMap((s) => s.items)]
            .filter((i) => i.type === 'track')
            .slice(0, 3)
            .forEach((t) => prefetchStream(t));
        })
        .catch(() => undefined)
        .finally(() => {
          window.clearTimeout(safety);
          if (dataSeq === feedSeqRef.current.home) setFeedTabLoading('home', false);
        });
    },
    [
      lang,
      feedSeqRef,
      setFeedTabLoading,
      homeEmptyRef,
      showCachedHome,
      navigateTo,
      setSearchQuery,
      setActiveMood,
      setBrowseEmptyKind,
      setHomeSections,
      setHomeChips,
      setHomeHasMore,
      setQuickPicks,
      loadHomeNext,
      prefetchStream,
    ]
  );

  const reloadFeeds = useCallback(
    (newLang: Language, navigate = false) => {
      homeKeyRef.current = '';
      setHomeSections([]);
      setQuickPicks([]);
      setHomeChips([]);
      setHomeHasMore(false);
      loadHome(newLang, navigate);
      const exploreSeq = ++feedSeqRef.current.explore;
      getExplore(newLang)
        .then((data) => {
          if (exploreSeq !== feedSeqRef.current.explore) return;
          setExploreSections(stableOrderSections(data));
        })
        .catch(() => undefined);
    },
    [
      feedSeqRef,
      loadHome,
      setExploreSections,
      setHomeChips,
      setHomeHasMore,
      setHomeSections,
      setQuickPicks,
    ]
  );
  const changeLanguage = useCallback(
    async (newLang: Language) => {
      if (newLang === lang) return;
      await loadLanguage(newLang);
      localStorage.setItem('zenith_lang', newLang);
      setLang(newLang);
      clearHomeBrowseCache();
      reloadFeeds(newLang);
    },
    [lang, reloadFeeds, setLang]
  );
  const changeRegion = useCallback(() => {
    clearHomeBrowseCache();
    clearHomeSnapshot();
    reloadFeeds(lang);
  }, [lang, reloadFeeds]);

  useEffect(() => saveHiddenShelves(hiddenShelves), [hiddenShelves]);
  const showShelf = useCallback(
    (key: string) =>
      setHiddenShelves((prev) => {
        const next = { ...prev };
        delete next[key];
        return next;
      }),
    [setHiddenShelves]
  );
  const hideShelf = useCallback(
    (s: Section) => {
      const key = shelfKey(s);
      setHiddenShelves((prev) => ({ ...prev, [key]: hiddenShelfEntry(s) }));
      // oko stoi tuż przy strzałce „dalej”, więc przypadkowe ukrycie musi dać się cofnąć od razu
      pushToast(
        t.shelfHidden.replace('{name}', () => s.title),
        'info',
        5000,
        { label: t.undo, labelKey: 'undo', onClick: () => showShelf(key) }
      );
    },
    [t, setHiddenShelves, showShelf]
  );

  useEffect(() => {
    // tylko dane z sieci: zapis migawki pokazanej z migawki przedłużałby jej życie bez końca
    if (!homeKeyRef.current || !homeSections.length) return;
    saveHomeSnapshot({
      key: homeKeyRef.current,
      sections: homeSections,
      // stare picks z migawki pod świeżym kluczem żyłyby bez końca, gdy kontynuacja nie dojdzie
      quickPicks: quickFromCacheRef.current ? [] : quickPicks,
      chips: homeChips,
    });
  }, [homeSections, quickPicks, homeChips]);

  return {
    homeKeyRef,
    loadHomeNext,
    loadHome,
    reloadFeeds,
    changeLanguage,
    changeRegion,
    showShelf,
    hideShelf,
  };
}

export type HomeFeed = ReturnType<typeof useHome>;
