import { lazy, type RefObject, Suspense } from 'react';
import { openUrl } from '@tauri-apps/plugin-opener';
import { LogOut } from 'lucide-react';
import type { ArtistHeader, OpenedCollection, Track, TrackLikeStatus } from '../../api/youtube';
import type { Account } from '../../app/useAccount';
import type { AccountSwitch } from '../../app/useAccountSwitch';
import type { AppUpdate } from '../../app/useAppUpdate';
import type { Dialogs } from '../../app/useDialogs';
import type { LibraryActions } from '../../app/useLibrary';
import type { LibraryState } from '../../app/useLibraryState';
import type { PlayerState } from '../../app/usePlayerState';
import type { PlayItems } from '../../app/usePlayItems';
import type { PlaylistTargets } from '../../app/usePlaylistTargets';
import { type Language, type Strings, translations } from '../../i18n';
import { GITHUB_RELEASES } from '../../utils/appUpdate';
import { ConfirmDialog } from '../dialogs/ConfirmDialog';
import { FolderDialog } from '../dialogs/FolderDialog';
import { NewPlaylistDialog } from '../dialogs/NewPlaylistDialog';
import { PlaylistEditDialog } from '../dialogs/PlaylistEditDialog';
import { pushToast } from '../Toast';
import { TrackMenu } from '../TrackMenu';
import { UpdateDialog } from '../UpdateDialog';

const NerdStats = lazy(() => import('../player/NerdStats').then((m) => ({ default: m.NerdStats })));
const PlaylistManager = lazy(() =>
  import('../playlists/PlaylistManager').then((m) => ({ default: m.PlaylistManager }))
);
const LocalLibrary = lazy(() =>
  import('../LocalLibrary').then((m) => ({ default: m.LocalLibrary }))
);
const ScrobbleFixDialog = lazy(() =>
  import('../ScrobbleFixDialog').then((m) => ({ default: m.ScrobbleFixDialog }))
);
const SongTweakDialog = lazy(() =>
  import('../SongTweakDialog').then((m) => ({ default: m.SongTweakDialog }))
);
const TagsDialog = lazy(() => import('../LocalLibrary').then((m) => ({ default: m.TagsDialog })));
const ShareCardDialog = lazy(() =>
  import('../ShareCardDialog').then((m) => ({ default: m.ShareCardDialog }))
);
const ChannelDialog = lazy(() =>
  import('../ChannelDialog').then((m) => ({ default: m.ChannelDialog }))
);
const CollectionDialog = lazy(() =>
  import('../LocalLibrary').then((m) => ({ default: m.CollectionDialog }))
);

interface AppDialogsProps {
  player: PlayerState;
  dialogs: Dialogs;
  nerdSrc: () => string;
  library: LibraryState;
  lang: Language;
  t: Strings;
  update: AppUpdate;
  plugins: {
    pluginStates: Record<string, boolean>;
    togglePlugin: (id: string) => void;
    pluginChoices: Record<string, boolean>;
    discordClientId: string;
    saveDiscordClientId: (value: string) => void;
  };
  answerCloseAsk: (keep: boolean) => Promise<void>;
  libraryActions: LibraryActions;
  account: Account;
  accountSwitch: AccountSwitch;
  playItems: PlayItems;
  ratings: {
    applyTrackRating: (
      next: TrackLikeStatus,
      picked?: Track,
      batch?: { tail: Promise<unknown> } | undefined
    ) => void;
    toggleSave: () => void;
  };
  targets: PlaylistTargets;
  menu: {
    currentTrackLatest: RefObject<Track | null>;
    ctxMenuRef: RefObject<HTMLDivElement | null>;
    ctxRating: TrackLikeStatus;
    ctxLiked: boolean;
  };
  pages: {
    currentRefs: Pick<Track, 'album' | 'artistId' | 'albumId'> | undefined;
    refsTrackId: string | null;
    openTrackArtist: (picked?: Track) => Promise<void>;
    openTrackAlbum: (picked?: Track) => Promise<void>;
  };
  trackActions: {
    startFromVideoRef: RefObject<(id: string, polite: boolean) => Promise<boolean>>;
    startRadio: (track: Track) => Promise<void>;
    blockTrackArtist: (track: Track) => Promise<void>;
    removeFromOpenPlaylist: (tracks: Track[], list: Track) => Promise<boolean>;
    insertTrack: (t: Track | Track[], next: boolean) => boolean;
  };
  opened: {
    artistHeader: ArtistHeader | null;
    collectionPage: { collection: Track; items: Track[] } | null;
    ownPlaylist: boolean;
    keepInCollection: (t: Track) => boolean;
    shownCollectionItems: Track[];
    historyRemoval: { label: string; run: (tracks: Track[]) => Promise<false | undefined> };
    addSuggested: (x: Track) => Promise<boolean>;
    collectionRemoval:
      { label: string; run: (tracks: Track[]) => Promise<boolean> | undefined } | undefined;
    playCollectionPage: (mode: 'all' | 'shuffle', items: Track[]) => void;
    playCollectionRadio: (c: OpenedCollection) => undefined;
  };
}

export function AppDialogs({
  player,
  dialogs,
  nerdSrc,
  library,
  lang,
  t,
  update,
  plugins,
  answerCloseAsk,
  libraryActions,
  account,
  accountSwitch,
  playItems,
  ratings,
  targets,
  menu,
  pages,
  trackActions,
  opened,
}: AppDialogsProps) {
  const {
    closeAsk,
    setCloseAsk,
    logoutAsk,
    setLogoutAsk,
    channelPick,
    setChannelPick,
    localLibOpen,
    setLocalLibOpen,
    cardInfo,
    setCardInfo,
    tweakTrack,
    setTweakTrack,
    scrobbleTrack,
    setScrobbleTrack,
    tagTrack,
    setTagTrack,
    newCollectionFor,
    setNewCollectionFor,
    pmOpen,
    pmLink,
    setPmOpen,
    setPmLink,
    nerdOpen,
    setNerdOpen,
    ctxMenu,
    plEdit,
    setPlEdit,
    fdEdit,
    setFdEdit,
    npOpen,
    setNpOpen,
  } = dialogs;
  const { handleLogout } = account;
  const { switchToChannel } = accountSwitch;
  const { handleItemClick } = playItems;
  const { currentTrack, progressRef } = player;
  const { addTracksToCollection, leaveDeletedPlaylist, renameOwnPlaylist, deleteOwnPlaylist } =
    targets;
  const { libAccount, expireSession, setLibCategory } = library;
  const { loadUserPlaylists, loadLibrary } = libraryActions;
  const { updateOffer, setUpdateOffer, installAppUpdateRef } = update;

  return (
    <>
      {closeAsk && (
        <ConfirmDialog
          title={t.trayCloseTitle}
          text={t.trayCloseDesc}
          testId="tray-close-ask"
          onClose={() => setCloseAsk(false)}
        >
          <button
            type="button"
            className="np-cancel-btn"
            onClick={() => void answerCloseAsk(false)}
          >
            {t.trayCloseQuit}
          </button>
          <button type="button" className="np-create-btn" onClick={() => void answerCloseAsk(true)}>
            {t.trayCloseKeep}
          </button>
        </ConfirmDialog>
      )}
      {logoutAsk && (
        <ConfirmDialog
          title={t.logoutConfirm}
          text={t.logoutDesc}
          testId="logout-confirm"
          onClose={() => setLogoutAsk(false)}
        >
          <button type="button" className="np-cancel-btn" onClick={() => setLogoutAsk(false)}>
            {t.pmCancel}
          </button>
          <button
            type="button"
            className="settings-logout-btn"
            onClick={() => {
              setLogoutAsk(false);
              void handleLogout();
            }}
          >
            <LogOut size={16} />
            {t.logout}
          </button>
        </ConfirmDialog>
      )}
      <Suspense fallback={null}>
        {channelPick && (
          <ChannelDialog
            known={channelPick}
            lang={lang}
            onPick={(to, from) => void switchToChannel(to, from)}
            onClose={() => setChannelPick(null)}
          />
        )}
        {localLibOpen !== null && (
          <LocalLibrary
            lang={lang}
            start={localLibOpen === 'all' ? undefined : localLibOpen}
            onClose={() => setLocalLibOpen(null)}
            onPlay={(tracks, index, title) => {
              setLocalLibOpen(null);
              if (tracks[index]) void handleItemClick(tracks[index], title, tracks);
            }}
          />
        )}
        {cardInfo && (
          <ShareCardDialog lang={lang} info={cardInfo} onClose={() => setCardInfo(null)} />
        )}
        {tweakTrack && (
          <SongTweakDialog
            lang={lang}
            track={tweakTrack}
            now={tweakTrack.id === currentTrack?.id ? () => progressRef.current : undefined}
            onClose={() => setTweakTrack(null)}
          />
        )}
        {scrobbleTrack && (
          <ScrobbleFixDialog
            lang={lang}
            track={scrobbleTrack}
            onClose={() => setScrobbleTrack(null)}
          />
        )}
        {tagTrack && <TagsDialog lang={lang} track={tagTrack} onClose={() => setTagTrack(null)} />}
        {newCollectionFor && (
          <CollectionDialog
            lang={lang}
            onClose={() => setNewCollectionFor(null)}
            onDone={(id, name) => {
              setNewCollectionFor(null);
              void addTracksToCollection({ id, name }, newCollectionFor);
            }}
          />
        )}
      </Suspense>
      {pmOpen && (
        <Suspense fallback={null}>
          <PlaylistManager
            lang={lang}
            ownerName={libAccount?.name ?? null}
            importLink={pmLink ?? undefined}
            onClose={() => {
              setPmOpen(false);
              setPmLink(null);
            }}
            onSessionExpired={() => {
              expireSession();
              setPmOpen(false);
              setPmLink(null);
            }}
            onPlay={(tracks, index, title) => {
              if (tracks[index]) handleItemClick(tracks[index], title, tracks);
            }}
            onChanged={(change) => {
              void loadUserPlaylists();
              if (change?.deletedId) leaveDeletedPlaylist(change.deletedId);
            }}
          />
        </Suspense>
      )}
      {nerdOpen && (
        <Suspense fallback={null}>
          <NerdStats lang={lang} getSrc={nerdSrc} onClose={() => setNerdOpen(false)} />
        </Suspense>
      )}
      {updateOffer && (
        <UpdateDialog
          offer={updateOffer}
          lang={lang}
          onClose={() => setUpdateOffer(null)}
          onAction={() => {
            const offer = updateOffer;
            setUpdateOffer(null);
            if (offer.action === 'link') void openUrl(offer.url || `${GITHUB_RELEASES}/latest`);
            else void installAppUpdateRef.current();
          }}
        />
      )}
      {ctxMenu && (
        <TrackMenu
          ctxMenu={ctxMenu}
          player={player}
          dialogs={dialogs}
          library={library}
          t={t}
          plugins={plugins}
          ratings={ratings}
          targets={targets}
          menu={menu}
          pages={pages}
          trackActions={trackActions}
          opened={opened}
        />
      )}
      {plEdit && (
        <PlaylistEditDialog
          key={`${plEdit.mode}:${plEdit.pl.id}`}
          edit={plEdit}
          onRename={renameOwnPlaylist}
          onDelete={deleteOwnPlaylist}
          onClose={() => setPlEdit(null)}
          t={t}
        />
      )}
      {fdEdit && <FolderDialog edit={fdEdit} onClose={() => setFdEdit(null)} t={t} />}
      <NewPlaylistDialog
        open={npOpen}
        onClose={() => setNpOpen(false)}
        onCreated={() => {
          setLibCategory('playlists');
          loadLibrary('playlists');
        }}
        onSessionExpired={() => {
          expireSession();
          setNpOpen(false);
          pushToast(translations[lang].sessionExpired, 'error');
        }}
        lang={lang}
        t={t}
      />
    </>
  );
}
