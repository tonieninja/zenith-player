import { HardDrive, Library, Plus, RefreshCw, UserCircle } from 'lucide-react';
import type { Account } from '../app/useAccount';
import type { Dialogs } from '../app/useDialogs';
import type { LibraryActions } from '../app/useLibrary';
import type { LibraryState } from '../app/useLibraryState';
import type { OpenedCollectionState } from '../app/useOpenedCollection';
import type { PlayItems } from '../app/usePlayItems';
import type { ShownFeeds } from '../app/useShownFeeds';
import { BrowserImport } from '../components/BrowserImport';
import { LibrarySkeleton } from '../components/FeedUI';
import { LocalFilesSetting } from '../components/LocalFilesSetting';
import { ResultList } from '../components/ui/ResultList';
import { LIB_EMPTY_KEYS, LIBRARY_CATEGORIES } from '../constants/library';
import type { Language, Strings } from '../i18n';
import type { Pin } from '../utils/playlists';
import { hitsPlayIcon, trackTypeLabel } from '../utils/tracks';

interface LibraryViewProps {
  dialogs: Dialogs;
  library: LibraryState;
  lang: Language;
  t: Strings;
  libraryActions: LibraryActions;
  account: Account;
  playItems: PlayItems;
  openPin: (item: Pin) => void;
  shown: ShownFeeds;
  opened: OpenedCollectionState;
}

export function LibraryView({
  dialogs,
  library,
  lang,
  t,
  libraryActions,
  account,
  playItems,
  openPin,
  shown,
  opened,
}: LibraryViewProps) {
  const {
    libAuthed,
    libCategory,
    libLoading,
    sessionExpired,
    libAccount,
    authBootstrapping,
    libError,
  } = library;
  const { shownLibrary } = shown;
  const { handleLogin, refreshAuth, importBrowserSession } = account;
  const { changeLibCategory } = libraryActions;
  const { setNpOpen } = dialogs;
  const { historyRemoval } = opened;
  const { handleItemClick } = playItems;

  return !libAuthed && libCategory === 'landing' && !libLoading && !shownLibrary.length ? (
    <div className="library-empty-view">
      <div className="library-empty-icon">
        <Library size={56} strokeWidth={1.2} />
      </div>
      <h2 className="library-empty-title">{t.libraryEmptyTitle}</h2>
      <p className="library-empty-desc">{sessionExpired ? t.sessionExpired : t.libraryEmptyDesc}</p>
      <button className="library-signin-btn" onClick={handleLogin}>
        {t.signIn}
      </button>
      <button className="library-refresh-btn" onClick={refreshAuth}>
        <RefreshCw size={14} />
        {t.checkAgain}
      </button>
      <BrowserImport
        lang={lang}
        className="library-refresh-btn"
        onImported={importBrowserSession}
      />
      <button className="library-refresh-btn" onClick={() => changeLibCategory('local')}>
        <HardDrive size={14} />
        {t.libLocal}
      </button>
    </div>
  ) : (
    <div className="library-view">
      {libAccount && (
        <div className="library-account-banner">
          {libAccount.avatarUrl ? (
            <img src={libAccount.avatarUrl} alt="" className="library-account-avatar" />
          ) : (
            <div className="library-account-avatar placeholder">
              <UserCircle size={28} />
            </div>
          )}
          <div>
            <div className="library-account-name">{libAccount.name}</div>
            <div className="library-account-sub">{t.librarySignedInAs}</div>
          </div>
        </div>
      )}
      {!libAuthed && !authBootstrapping && libCategory !== 'local' && (
        <div className="library-account-banner">
          <div className="library-account-avatar placeholder">
            <UserCircle size={28} />
          </div>
          <div>
            <div className="library-account-name">{t.guestLibrary}</div>
            <div className="library-account-sub">
              {sessionExpired ? t.sessionExpired : t.guestLibraryDesc}
            </div>
          </div>
          <button className="library-refresh-btn" onClick={handleLogin}>
            {t.signIn}
          </button>
        </div>
      )}
      {libError && (
        <div className="library-error-banner">
          <span>{libError}</span>
          <button type="button" className="library-refresh-btn" onClick={refreshAuth}>
            <RefreshCw size={14} />
            {t.libraryRetry}
          </button>
        </div>
      )}
      <div className="library-chips-row">
        {LIBRARY_CATEGORIES.filter((cat) => libAuthed || cat.id !== 'subscriptions').map((cat) => (
          <button
            key={cat.id}
            className={`library-chip ${libCategory === cat.id ? 'active' : ''}`}
            onClick={() => changeLibCategory(cat.id)}
          >
            {t[cat.labelKey]}
          </button>
        ))}
        {libAuthed && (
          <button
            className="library-newpl-btn"
            onClick={() => {
              setNpOpen(true);
            }}
          >
            <Plus size={15} />
            {t.newPlaylist}
          </button>
        )}
      </div>
      {libCategory === 'local' && <LocalFilesSetting lang={lang} />}
      {authBootstrapping || libLoading ? (
        <LibrarySkeleton />
      ) : shownLibrary.length === 0 ? (
        <div className="empty-state-message">
          <h2>{t.noResults}</h2>
          <p>{t[LIB_EMPTY_KEYS[libCategory]]}</p>
          {libAuthed && libCategory !== 'local' && (
            <div className="library-empty-actions">
              <button className="library-refresh-btn" onClick={refreshAuth}>
                <RefreshCw size={14} />
                {t.checkAgain}
              </button>
            </div>
          )}
        </div>
      ) : (
        shownLibrary.map((section, sIdx) => {
          const mixed = section.items.some((x) => x.type !== section.items[0].type);
          return (
            <section key={`${section.title}-${sIdx}`} className="library-section">
              {shownLibrary.length > 1 && (
                <h3 className="library-section-title">{section.title}</h3>
              )}
              <ResultList
                items={section.items}
                // w sekcji samych playlist plakietka „Playlista” przy każdym wierszu nic nie mówi
                badge={(item) => (mixed ? trackTypeLabel(item.type, t) : null)}
                remove={libCategory === 'history' ? historyRemoval : undefined}
                onClick={(item, e) => {
                  if (item.id.startsWith('lib:')) return openPin(item);
                  const play = hitsPlayIcon(e);
                  void handleItemClick(item, section.title, section.items, play);
                }}
              />
            </section>
          );
        })
      )}
    </div>
  );
}
