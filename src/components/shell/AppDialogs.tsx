import { lazy, type RefObject, Suspense } from 'react';
import { openUrl } from '@tauri-apps/plugin-opener';
import { LogOut, Trash2 } from 'lucide-react';
import type { Track, TrackLikeStatus } from '../../api/youtube';
import type { Account } from '../../app/useAccount';
import type { AccountSwitch } from '../../app/useAccountSwitch';
import type { AppUpdate } from '../../app/useAppUpdate';
import type { Dialogs } from '../../app/useDialogs';
import type { LibraryActions } from '../../app/useLibrary';
import type { LibraryState } from '../../app/useLibraryState';
import type { OpenedCollectionState } from '../../app/useOpenedCollection';
import type { PlayerState } from '../../app/usePlayerState';
import type { PlayItems } from '../../app/usePlayItems';
import type { PlaylistTargets } from '../../app/usePlaylistTargets';
import type { Ratings } from '../../app/useRatings';
import { type Language, type Strings, translations } from '../../i18n';
import { GITHUB_RELEASES } from '../../utils/appUpdate';
import { tracksLabel } from '../../utils/playlists';
import { ConfirmDialog } from '../dialogs/ConfirmDialog';
import { FolderDialog } from '../dialogs/FolderDialog';
import { NewPlaylistDialog } from '../dialogs/NewPlaylistDialog';
import { PlaylistEditDialog } from '../dialogs/PlaylistEditDialog';
import { TitledDialog } from '../dialogs/TitledDialog';
import { pushToast } from '../Toast';
import { TrackMenu } from '../TrackMenu';
import { UpdateDialog } from '../UpdateDialog';

const NerdStats = lazy(() => import('../player/NerdStats').then((m) => ({ default: m.NerdStats })));
const WindowKeysSettings = lazy(() =>
  import('../plugins/WindowKeysSettings').then((m) => ({ default: m.WindowKeysSettings }))
);
const PlaylistManager = lazy(() =>
  import('../playlists/PlaylistManager').then((m) => ({ default: m.PlaylistManager }))
);
const ScrobbleFixDialog = lazy(() =>
  import('../ScrobbleFixDialog').then((m) => ({ default: m.ScrobbleFixDialog }))
);
const SongTweakDialog = lazy(() =>
  import('../SongTweakDialog').then((m) => ({ default: m.SongTweakDialog }))
);
const FileTagsDialog = lazy(() =>
  import('../library/FileTagsDialog').then((m) => ({ default: m.FileTagsDialog }))
);
const CreditsDialog = lazy(() =>
  import('../CreditsDialog').then((m) => ({ default: m.CreditsDialog }))
);
const ArtistRadioDialog = lazy(() =>
  import('../ArtistRadioDialog').then((m) => ({ default: m.ArtistRadioDialog }))
);
const MoveMusic = lazy(() =>
  import('../playlists/MoveMusic').then((m) => ({ default: m.MoveMusic }))
);
const TastePicker = lazy(() => import('../TastePicker').then((m) => ({ default: m.TastePicker })));
const TagsDialog = lazy(() =>
  import('../library/TagsDialog').then((m) => ({ default: m.TagsDialog }))
);
const ShareCardDialog = lazy(() =>
  import('../ShareCardDialog').then((m) => ({ default: m.ShareCardDialog }))
);
const ChannelDialog = lazy(() =>
  import('../ChannelDialog').then((m) => ({ default: m.ChannelDialog }))
);
const CollectionDialog = lazy(() =>
  import('../library/CollectionDialog').then((m) => ({ default: m.CollectionDialog }))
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
  ratings: Ratings;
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
  opened: OpenedCollectionState;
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
    uploadsAsk,
    setUploadsAsk,
    channelPick,
    setChannelPick,
    cardInfo,
    setCardInfo,
    tweakTrack,
    setTweakTrack,
    scrobbleTrack,
    setScrobbleTrack,
    tagTrack,
    setTagTrack,
    creditsTrack,
    setCreditsTrack,
    fileTagsTrack,
    setFileTagsTrack,
    radioSeeds,
    setRadioSeeds,
    tasteOpen,
    setTasteOpen,
    newCollectionFor,
    setNewCollectionFor,
    pmOpen,
    moveLink,
    setMoveLink,
    setPmOpen,
    nerdOpen,
    setNerdOpen,
    keysOpen,
    setKeysOpen,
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
  const { handleItemClick, handleCollectionClick } = playItems;
  const { currentTrack, progressRef } = player;
  const { addTracksToCollection, leaveDeletedPlaylist, renameOwnPlaylist, deleteOwnPlaylist } =
    targets;
  const { libAccount, expireSession, showLibrary } = library;
  const { loadUserPlaylists, loadLibrary, removeUploads } = libraryActions;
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
      {uploadsAsk && (
        <ConfirmDialog
          title={t.upDeleteTitle}
          text={t.upDeleteDesc.replace('{count}', () => tracksLabel(uploadsAsk.length, t))}
          testId="uploads-confirm"
          onClose={() => setUploadsAsk(null)}
        >
          <button type="button" className="np-cancel-btn" onClick={() => setUploadsAsk(null)}>
            {t.pmCancel}
          </button>
          <button
            type="button"
            className="settings-logout-btn"
            onClick={() => {
              setUploadsAsk(null);
              void removeUploads(uploadsAsk);
            }}
          >
            <Trash2 size={16} />
            {t.upDelete}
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
        {creditsTrack && (
          <CreditsDialog lang={lang} track={creditsTrack} onClose={() => setCreditsTrack(null)} />
        )}
        {fileTagsTrack && (
          <FileTagsDialog
            track={fileTagsTrack}
            onSaved={player.retag}
            onClose={() => setFileTagsTrack(null)}
            t={t}
          />
        )}
        {radioSeeds && (
          <ArtistRadioDialog
            lang={lang}
            first={radioSeeds}
            onStart={(radio) => {
              setRadioSeeds(null);
              void handleCollectionClick(radio);
            }}
            onClose={() => setRadioSeeds(null)}
          />
        )}
        {tasteOpen && (
          <TitledDialog title={t.tasteTitle} onClose={() => setTasteOpen(false)} t={t}>
            <p className="plugin-desc">{t.tasteDesc}</p>
            <TastePicker lang={lang} onSaved={() => setTasteOpen(false)} />
          </TitledDialog>
        )}
        {newCollectionFor && (
          <CollectionDialog
            t={t}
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
            onImport={() => setMoveLink('')}
            onClose={() => setPmOpen(false)}
            onSessionExpired={() => {
              expireSession();
              setPmOpen(false);
            }}
            onPlay={(tracks, index, title) => {
              if (tracks[index]) void handleItemClick(tracks[index], title, tracks);
            }}
            onChanged={(change) => {
              void loadUserPlaylists();
              if (change?.deletedId) leaveDeletedPlaylist(change.deletedId);
            }}
          />
        </Suspense>
      )}
      {moveLink !== null && (
        <Suspense fallback={null}>
          <MoveMusic lang={lang} link={moveLink} onClose={() => setMoveLink(null)} />
        </Suspense>
      )}
      {nerdOpen && (
        <Suspense fallback={null}>
          <NerdStats lang={lang} getSrc={nerdSrc} onClose={() => setNerdOpen(false)} />
        </Suspense>
      )}
      {keysOpen && (
        <TitledDialog
          title={t['pluginName_keyboard-shortcuts']}
          onClose={() => setKeysOpen(false)}
          t={t}
        >
          <Suspense fallback={null}>
            <WindowKeysSettings t={t} />
          </Suspense>
        </TitledDialog>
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
          showLibrary('playlists');
          void loadLibrary('playlists');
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
