import { type ReactNode, useDeferredValue, useMemo, useState } from 'react';
import { Plus, RefreshCw, Settings2, UserCircle } from 'lucide-react';
import type { Collection, ShelfView } from '../api/library';
import { collectionOf, useOwnShelf } from '../api/library';
import { isOwnCategory, type LibraryCategory, type Section } from '../api/youtube';
import type { Account } from '../app/useAccount';
import type { Dialogs } from '../app/useDialogs';
import type { LibraryActions } from '../app/useLibrary';
import type { LibraryState } from '../app/useLibraryState';
import type { Navigation } from '../app/useNavigation';
import type { OpenedCollectionState } from '../app/useOpenedCollection';
import type { PlayerState } from '../app/usePlayerState';
import type { PlayItems } from '../app/usePlayItems';
import type { QueueView } from '../app/useQueueActions';
import type { ShownFeeds } from '../app/useShownFeeds';
import { BrowserImport } from '../components/BrowserImport';
import { CollectionView } from '../components/feed/CollectionView';
import { LibrarySkeleton } from '../components/FeedUI';
import { CollectionDialog } from '../components/library/CollectionDialog';
import { DownloadsBar } from '../components/library/DownloadsBar';
import { OwnShelves } from '../components/library/OwnShelves';
import { SmartPending } from '../components/library/SmartPending';
import { SmartPlaylistDialog } from '../components/library/SmartPlaylistDialog';
import { UploadsBar } from '../components/library/UploadsBar';
import { LocalFilesSetting } from '../components/LocalFilesSetting';
import { ListTools } from '../components/ui/ListTools';
import type { PopoverItem } from '../components/ui/PopoverMenu';
import { ResultList } from '../components/ui/ResultList';
import type { RowsRemoval } from '../components/ui/SelectionBar';
import { LIB_EMPTY_KEYS, LIBRARY_CATEGORIES } from '../constants/library';
import type { Language, Strings } from '../i18n';
import { filterList, sortList, useListView } from '../utils/listView';
import type { Pin } from '../utils/playlists';
import { hitsPlayIcon, trackTypeLabel } from '../utils/tracks';

interface LibraryViewProps {
  player: PlayerState;
  dialogs: Dialogs;
  library: LibraryState;
  lang: Language;
  t: Strings;
  nav: Navigation;
  libraryActions: LibraryActions;
  account: Account;
  playItems: PlayItems;
  openPin: (item: Pin) => void;
  shown: ShownFeeds;
  opened: OpenedCollectionState;
  queueView: QueueView;
}

/** Zakładka z playlistami, albumami czy wykonawcami: sekcje ze wspólnym szukaniem i sortowaniem. */
function LibrarySections({
  category,
  sections,
  remove,
  tools,
  onItemClick,
  openPin,
  lang,
  t,
}: {
  category: LibraryCategory;
  sections: Section[];
  remove?: RowsRemoval;
  tools: ReactNode;
  onItemClick: PlayItems['handleItemClick'];
  openPin: (item: Pin) => void;
  lang: Language;
  t: Strings;
}) {
  const [view, change] = useListView(`library-${category}`);
  const query = useDeferredValue(view.query);
  const shown = useMemo(
    () =>
      sections
        .map((s) => ({
          ...s,
          items: filterList(sortList(s.items, view.by, view.desc, lang), query),
        }))
        .filter((s) => s.items.length),
    [sections, view.by, view.desc, query, lang]
  );
  return (
    <>
      <ListTools view={view} onChange={change} sorts={['order', 'title', 'artist']} t={t}>
        {tools}
      </ListTools>
      {!shown.length && (
        <p className="empty-state-message" role="status">
          {t.noResults}
        </p>
      )}
      {shown.map((section, sIdx) => {
        const mixed = section.items.some((x) => x.type !== section.items[0].type);
        return (
          <section key={`${section.title}-${sIdx}`} className="library-section">
            {(sections.length > 1 || category === 'landing') && (
              <h3 className="library-section-title">{section.title}</h3>
            )}
            <ResultList
              items={section.items}
              // w sekcji samych playlist plakietka „Playlista” przy każdym wierszu nic nie mówi
              badge={(item) => (mixed ? trackTypeLabel(item, t) : null)}
              remove={remove}
              onClick={(item, e) => {
                if (collectionOf(item.id) !== null) return openPin(item);
                void onItemClick(item, section.title, section.items, hitsPlayIcon(e));
              }}
            />
          </section>
        );
      })}
    </>
  );
}

export function LibraryView({
  player,
  dialogs,
  library,
  lang,
  t,
  nav,
  libraryActions,
  account,
  playItems,
  openPin,
  shown,
  opened,
  queueView,
}: LibraryViewProps) {
  const { currentTrack } = player;
  const {
    libAuthed,
    libCategory,
    libView,
    libLoading,
    sessionExpired,
    authBootstrapping,
    libError,
  } = library;
  const { shownLibrary } = shown;
  const { handleLogin, refreshAuth, importBrowserSession } = account;
  const { loadLibrary, uploads } = libraryActions;
  const { setNpOpen, setPmOpen, setPlEdit, setFdEdit } = dialogs;
  const { collectionPage, shownCollectionItems, keepInCollection, historyRemoval } = opened;
  const { handleItemClick } = playItems;
  const { openLibrary, openSettings } = nav;
  const { collections } = useOwnShelf();
  const [dialog, setDialog] = useState<'new' | 'smart' | Collection | null>(null);
  const [justSaved, setJustSaved] = useState<number | null>(null);
  const own = isOwnCategory(libCategory);
  const guest = !libAuthed && !authBootstrapping;
  const open = libCategory === 'collections' ? libView : null;
  const collection = collections.find((c) => c.id === collectionOf(open));
  const hello = guest && libCategory === 'landing' && !shownLibrary.length;

  const collectionMenu = (c: Collection): PopoverItem[] => {
    const pl = {
      id: `lib:${c.id}`,
      type: 'playlist' as const,
      title: c.name,
      artist: '',
      cover: '',
    };
    return [
      {
        key: 'edit',
        label: c.rule ? t.smartEdit : t.libRenameCollection,
        onSelect: () => (c.rule ? setDialog(c) : setPlEdit({ mode: 'rename', pl })),
      },
      {
        key: 'folder',
        label: t.moveToFolder,
        onSelect: () => setFdEdit({ mode: 'move', plId: pl.id }),
      },
      {
        key: 'delete',
        label: t.libDeleteCollection,
        danger: true,
        onSelect: () => setPlEdit({ mode: 'delete', pl }),
      },
    ];
  };
  const downloadsBar = libCategory === 'downloads' && (
    <DownloadsBar
      items={collectionPage?.items ?? []}
      current={currentTrack}
      reload={() => void loadLibrary('downloads')}
      openSettings={() => openSettings('library', 'downloads')}
      t={t}
    />
  );
  const playlistTools = libAuthed && (libCategory === 'playlists' || libCategory === 'landing') && (
    <>
      <button type="button" className="np-cancel-btn" onClick={() => setPmOpen(true)}>
        <Settings2 size={15} /> {t.pmOpen}
      </button>
      <button type="button" className="library-newpl-btn" onClick={() => setNpOpen(true)}>
        <Plus size={15} /> {t.newPlaylist}
      </button>
    </>
  );

  const uploaded = libCategory === 'uploads' || libCategory === 'uploadAlbums';
  const tools = uploaded ? <UploadsBar now={uploads} lang={lang} t={t} /> : playlistTools;

  const list = () => {
    if (libLoading || (authBootstrapping && !own)) return <LibrarySkeleton />;
    if (libCategory === 'collections' && !collectionPage)
      return (
        <OwnShelves
          onOpen={(view: ShelfView) => openLibrary('collections', view)}
          onNew={() => setDialog('new')}
          onNewSmart={() => setDialog('smart')}
          t={t}
        />
      );
    if (collectionPage)
      return (
        <CollectionView
          key={collectionPage.collection.id}
          collection={collectionPage.collection}
          kind={t.library}
          allItems={collectionPage.items}
          items={shownCollectionItems}
          keep={keepInCollection}
          album={false}
          currentId={currentTrack?.id}
          onItemClick={handleItemClick}
          onPlay={opened.playCollectionPage}
          onSave={() => Promise.resolve()}
          onQueue={queueView.queueCollection}
          onRadio={opened.playCollectionRadio}
          remove={opened.collectionRemoval}
          library={{
            menu: collection && collectionMenu(collection),
            order: collection?.rule ? t.smartOrder : undefined,
            notice:
              collection?.rule && (collection.rule.bpm || collection.rule.genre) ? (
                <SmartPending
                  // zmieniona reguła to inne utwory do sprawdzenia
                  key={`${collection.id}${JSON.stringify(collection.rule)}`}
                  id={collection.id}
                  rule={collection.rule}
                  start={justSaved === collection.id}
                  t={t}
                />
              ) : (
                downloadsBar || (uploaded && tools)
              ),
            empty: (
              <p className="library-empty-list">
                {collection?.rule ? t.smartEmpty : t.libLocalEmpty}
              </p>
            ),
          }}
          t={t}
        />
      );
    if (!shownLibrary.length)
      return (
        <div className="empty-state-message">
          {libCategory === 'favorites' && <h2>{t.favsEmptyTitle}</h2>}
          {libCategory === 'downloads' && <h2>{t.dlEmpty}</h2>}
          <p>{t[LIB_EMPTY_KEYS[libCategory]]}</p>
          <div className="library-empty-actions">
            {downloadsBar || tools}
            {libAuthed && !own && (
              <button type="button" className="library-refresh-btn" onClick={refreshAuth}>
                <RefreshCw size={14} />
                {t.checkAgain}
              </button>
            )}
          </div>
        </div>
      );
    return (
      <LibrarySections
        key={libCategory}
        category={libCategory}
        sections={shownLibrary}
        remove={libCategory === 'history' && libAuthed ? historyRemoval : undefined}
        tools={tools}
        onItemClick={handleItemClick}
        openPin={openPin}
        lang={lang}
        t={t}
      />
    );
  };
  const chip = (category: LibraryCategory, label: string, on = libCategory === category) => (
    <button
      key={category}
      type="button"
      className={`library-chip${on ? ' active' : ''}`}
      aria-pressed={on}
      onClick={() => openLibrary(category)}
    >
      {label}
    </button>
  );

  return (
    <div className="library-view">
      <h1 className="sr-only">{t.library}</h1>
      <div className="library-chips-row" role="group" aria-label={t.library}>
        {LIBRARY_CATEGORIES.filter((c) => !guest || !c.account).map((c) =>
          chip(
            c.id,
            t[c.labelKey],
            libCategory === c.id ||
              (c.id === 'history' && libCategory === 'heard') ||
              (c.id === 'uploads' && uploaded)
          )
        )}
      </div>
      {guest && !own && !hello && (
        <div className="library-account-banner">
          <UserCircle size={24} />
          <span>{sessionExpired ? t.sessionExpired : t.guestLibraryDesc}</span>
          <button type="button" className="library-refresh-btn" onClick={handleLogin}>
            {t.signIn}
          </button>
        </div>
      )}
      {libError && (
        <div className="library-error-banner">
          <span>{libError}</span>
          <button
            type="button"
            className="library-refresh-btn"
            onClick={own ? () => void loadLibrary(libCategory) : refreshAuth}
          >
            <RefreshCw size={14} />
            {t.libraryRetry}
          </button>
        </div>
      )}
      {libAuthed && (libCategory === 'history' || libCategory === 'heard') && (
        <div className="library-chips-row is-sub" role="group" aria-label={t.libHistory}>
          {chip('history', 'YouTube Music')}
          {chip('heard', t.libThisComputer)}
        </div>
      )}
      {libAuthed && uploaded && (
        <div className="library-chips-row is-sub" role="group" aria-label={t.libUploads}>
          {chip('uploads', t.libSongs)}
          {chip('uploadAlbums', t.libAlbums)}
        </div>
      )}
      {libCategory === 'local' && <LocalFilesSetting lang={lang} />}
      {hello && !libLoading ? (
        <div className="library-empty-view">
          <h2 className="library-empty-title">{t.libraryEmptyTitle}</h2>
          <p className="library-empty-desc">
            {sessionExpired ? t.sessionExpired : t.libraryEmptyDesc}
          </p>
          <button type="button" className="library-signin-btn" onClick={handleLogin}>
            {t.signIn}
          </button>
          <div className="library-empty-actions">
            <button type="button" className="library-refresh-btn" onClick={refreshAuth}>
              <RefreshCw size={14} />
              {t.checkAgain}
            </button>
            <BrowserImport
              lang={lang}
              className="library-refresh-btn"
              onImported={importBrowserSession}
            />
          </div>
        </div>
      ) : (
        list()
      )}
      {dialog === 'new' && (
        <CollectionDialog
          onClose={() => setDialog(null)}
          onDone={(id) => {
            setDialog(null);
            openLibrary('collections', `lib:${id}`);
          }}
          t={t}
        />
      )}
      {dialog && dialog !== 'new' && (
        <SmartPlaylistDialog
          lang={lang}
          initial={dialog === 'smart' ? undefined : dialog}
          onClose={() => setDialog(null)}
          onDone={(id) => {
            setDialog(null);
            setJustSaved(id);
            openLibrary('collections', `lib:${id}`);
          }}
        />
      )}
    </div>
  );
}
