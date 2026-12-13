import { useEffect, useMemo, useState } from 'react';
import {
  ChartColumn,
  ChevronLeft,
  ChevronRight,
  Compass,
  Heart,
  Home,
  Library,
  PanelLeftClose,
  PanelLeftOpen,
  Puzzle,
  Settings,
  Settings2,
  Sparkles,
} from 'lucide-react';
import { useOwnShelf } from '../../api/library';
import { FOR_YOU_ID, SIDEBAR_COLLAPSED_KEY } from '../../app/shared';
import type { Browse } from '../../app/useBrowse';
import type { Dialogs } from '../../app/useDialogs';
import type { FeedState } from '../../app/useFeedState';
import type { HistoryNav } from '../../app/useHistoryNav';
import type { HomeFeed } from '../../app/useHome';
import type { LibraryState } from '../../app/useLibraryState';
import type { Navigation } from '../../app/useNavigation';
import { DROP_FAVORITES } from '../../app/useTrackDrag';
import type { Strings } from '../../i18n';
import { withKey } from '../../plugins/keyboardShortcuts';
import { scrollBehavior } from '../../utils/motion';
import { type Pin, sidebarLists } from '../../utils/playlists';
import { browseIdFromMood } from '../../utils/tracks';
import { SidebarPlaylists } from '../SidebarPlaylists';
import { clickOnKey } from '../ui/keyboard';

interface SidebarProps {
  nav: Navigation;
  home: HomeFeed;
  browse: Browse;
  pageHistory: HistoryNav;
  feeds: FeedState;
  library: LibraryState;
  dialogs: Dialogs;
  hasTaste: boolean;
  t: Strings;
  openPin: (item: Pin) => void;
  canGoBack: boolean;
}

export function Sidebar({
  nav,
  home,
  browse,
  pageHistory,
  feeds,
  library,
  dialogs,
  hasTaste,
  t,
  openPin,
  canGoBack,
}: SidebarProps) {
  const { settingsAt, activeTab, forwardDepth, navigateTo, openLibrary, openSettings } = nav;
  const { homeKeyRef, loadHome } = home;
  const { loadExplore, openForYou } = browse;
  const { goBack, goForward } = pageHistory;
  const { activeMood } = feeds;
  const { libAuthed, userPlaylists, libCategory, libView } = library;
  const { collections } = useOwnShelf();
  const { setPmOpen, setPlEdit, setFdEdit } = dialogs;
  const [sidebarCollapsed, setSidebarCollapsed] = useState(
    () => localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === '1'
  );

  useEffect(() => {
    document.documentElement.classList.toggle('sidebar-collapsed', sidebarCollapsed);
  }, [sidebarCollapsed]);
  const sidebarPlaylists = useMemo(
    () => sidebarLists(userPlaylists, collections),
    [userPlaylists, collections]
  );
  const inFavorites = activeTab === 'library' && libCategory === 'favorites';
  const openId =
    activeTab === 'mood'
      ? browseIdFromMood(activeMood)
      : activeTab === 'library' && libCategory === 'collections'
        ? libView
        : null;
  return (
    <aside className="sidebar">
      <div className="brand">
        <span>ZENITH</span>
      </div>
      <nav className="nav-menu">
        <div className="nav-history">
          <div
            className={`nav-item back-btn${canGoBack ? '' : ' is-placeholder'}`}
            aria-hidden={!canGoBack}
            role="button"
            tabIndex={canGoBack ? 0 : -1}
            aria-label={t.back}
            title={withKey(t.back, 'nav-back')}
            onKeyDown={clickOnKey}
            onClick={goBack}
          >
            <ChevronLeft size={22} />
            <span>{t.back}</span>
          </div>
          {forwardDepth > 0 && (
            <div
              className="nav-item forward-btn"
              role="button"
              tabIndex={0}
              aria-label={t.navForward}
              title={withKey(t.navForward, 'nav-forward')}
              data-testid="nav-forward"
              onKeyDown={clickOnKey}
              onClick={goForward}
            >
              <ChevronRight size={22} />
            </div>
          )}
        </div>
        <div
          className={`nav-item ${activeTab === 'home' ? 'active' : ''}`}
          aria-current={activeTab === 'home' ? 'page' : undefined}
          role="button"
          tabIndex={0}
          aria-label={t.home}
          title={t.home}
          onKeyDown={clickOnKey}
          onClick={() => {
            // drugi klik na Głównej tylko wraca na górę, bez pobierania i przebudowy półek
            if (activeTab === 'home' && homeKeyRef.current) {
              document
                .querySelector<HTMLElement>('.content-area .content-scrollable')
                ?.scrollTo({ top: 0, behavior: scrollBehavior() });
            } else loadHome();
          }}
          data-tour="home"
        >
          <Home size={22} />
          <span>{t.home}</span>
        </div>
        <div
          className={`nav-item ${activeTab === 'explore' ? 'active' : ''}`}
          aria-current={activeTab === 'explore' ? 'page' : undefined}
          role="button"
          tabIndex={0}
          aria-label={t.explore}
          title={t.explore}
          onKeyDown={clickOnKey}
          onClick={() => loadExplore()}
        >
          <Compass size={22} />
          <span>{t.explore}</span>
        </div>
        {(libAuthed || hasTaste) && (
          <div
            className={`nav-item ${activeTab === 'mood' && activeMood === FOR_YOU_ID ? 'active' : ''}`}
            aria-current={activeTab === 'mood' && activeMood === FOR_YOU_ID ? 'page' : undefined}
            role="button"
            tabIndex={0}
            aria-label={t.forYou}
            title={t.forYou}
            onKeyDown={clickOnKey}
            onClick={openForYou}
          >
            <Sparkles size={22} />
            <span>{t.forYou}</span>
          </div>
        )}
        {hasTaste && (
          <div
            className={`nav-item ${activeTab === 'recap' ? 'active' : ''}`}
            aria-current={activeTab === 'recap' ? 'page' : undefined}
            role="button"
            tabIndex={0}
            aria-label={t.recapTitle}
            title={t.recapTitle}
            onKeyDown={clickOnKey}
            onClick={() => navigateTo('recap')}
          >
            <ChartColumn size={22} />
            <span>{t.recapTitle}</span>
          </div>
        )}
        <div
          className={`nav-item ${activeTab === 'library' && !inFavorites ? 'active' : ''}`}
          aria-current={activeTab === 'library' && !inFavorites ? 'page' : undefined}
          role="button"
          tabIndex={0}
          aria-label={t.library}
          title={t.library}
          onKeyDown={clickOnKey}
          onClick={() => navigateTo('library')}
          data-tour="library"
        >
          <Library size={22} />
          <span>{t.library}</span>
        </div>
      </nav>
      <div className="playlists-section">
        <div className="section-title-row">
          <span className="section-title">{t.playlistsTitle}</span>
          {libAuthed && (
            <button
              type="button"
              className="section-title-action pm-open-link"
              aria-label={t.pmOpen}
              title={t.pmOpen}
              onClick={() => setPmOpen(true)}
            >
              <Settings2 size={15} />
            </button>
          )}
        </div>
        <SidebarPlaylists
          playlists={sidebarPlaylists}
          activeId={openId}
          onOpen={openPin}
          onEdit={(mode, pl) => setPlEdit({ mode, pl })}
          onMoveToFolder={(id) => setFdEdit({ mode: 'move', plId: id })}
          onRenameFolder={(f) => setFdEdit({ mode: 'rename', folderId: f.id, name: f.name })}
          t={t}
        >
          <div
            className={`nav-item playlist-link ${inFavorites ? 'active' : ''}`}
            aria-current={inFavorites ? 'page' : undefined}
            role="button"
            tabIndex={0}
            aria-label={t.favs}
            title={t.favs}
            onKeyDown={clickOnKey}
            onClick={() => openLibrary('favorites')}
            data-drop-list={DROP_FAVORITES}
          >
            <Heart size={18} />
            <span>{t.favs}</span>
          </div>
        </SidebarPlaylists>
      </div>
      <div className="sidebar-bottom-actions">
        <button
          type="button"
          className="nav-item settings-link hide-on-mobile"
          data-testid="sidebar-collapse"
          aria-label={sidebarCollapsed ? t.sidebarExpand : t.sidebarCollapse}
          title={sidebarCollapsed ? t.sidebarExpand : t.sidebarCollapse}
          aria-expanded={!sidebarCollapsed}
          onClick={() => {
            localStorage.setItem(SIDEBAR_COLLAPSED_KEY, sidebarCollapsed ? '0' : '1');
            setSidebarCollapsed(!sidebarCollapsed);
          }}
        >
          {sidebarCollapsed ? <PanelLeftOpen size={22} /> : <PanelLeftClose size={22} />}
          <span>{sidebarCollapsed ? t.sidebarExpand : t.sidebarCollapse}</span>
        </button>
        <button
          type="button"
          className={`nav-item settings-link ${activeTab === 'settings' && settingsAt.cat === 'plugins' ? 'active' : ''}`}
          aria-current={
            activeTab === 'settings' && settingsAt.cat === 'plugins' ? 'page' : undefined
          }
          data-tour="plugins"
          data-testid="open-plugins"
          aria-label={t.plugins}
          title={t.plugins}
          onClick={() => openSettings('plugins')}
        >
          <Puzzle size={22} />
          <span>{t.plugins}</span>
        </button>
        <button
          type="button"
          className={`nav-item settings-link ${activeTab === 'settings' && settingsAt.cat !== 'plugins' ? 'active' : ''}`}
          aria-current={
            activeTab === 'settings' && settingsAt.cat !== 'plugins' ? 'page' : undefined
          }
          data-testid="open-settings"
          aria-label={t.settings}
          title={t.settings}
          onClick={() => openSettings()}
        >
          <Settings size={22} />
          <span>{t.settings}</span>
        </button>
      </div>
    </aside>
  );
}
