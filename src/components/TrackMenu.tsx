import { createPortal } from 'react-dom';
import { Check } from 'lucide-react';
import { isEditablePlaylist, nextLikeStatus, toPlainPlaylistId } from '../api/youtube';
import type { Dialogs } from '../app/useDialogs';
import type { LibraryState } from '../app/useLibraryState';
import type { OpenedCollectionState } from '../app/useOpenedCollection';
import type { PlayerState } from '../app/usePlayerState';
import type { PlaylistTargets } from '../app/usePlaylistTargets';
import type { PluginStatesBag } from '../app/usePluginStates';
import type { Ratings } from '../app/useRatings';
import type { TrackActions } from '../app/useTrackActions';
import type { TrackMenuState } from '../app/useTrackMenu';
import type { TrackPages } from '../app/useTrackPages';
import { isNativeAudio } from '../audio/engine';
import type { Strings } from '../i18n';
import { copyTrackLink } from '../plugins/copyTrackLink';
import { hideTrack } from '../plugins/hiddenTracks';
import { isLocalTrackId, isYouTubeVideoId, trackCover } from '../utils/covers';
import { isEpisode, showOf } from '../utils/episodes';
import { lastFirst } from '../utils/lastPlaylist';
import { DOWNLOADS_ID } from '../plugins/offlineDownloads';
import { formatTime } from '../utils/playback';
import { collectionLabel, playlistShelf } from '../utils/playlists';
import { isVideoTrackId } from '../utils/tracks';
import { downloadNow, saveCopies } from './library/downloads';
import { pushToast } from './Toast';
import { menuKeyIndex } from './ui/PopoverMenu';

interface TrackMenuProps {
  ctxMenu: NonNullable<Dialogs['ctxMenu']>;
  player: PlayerState;
  dialogs: Dialogs;
  library: LibraryState;
  t: Strings;
  plugins: PluginStatesBag;
  ratings: Ratings;
  targets: PlaylistTargets;
  menu: TrackMenuState;
  pages: TrackPages;
  trackActions: TrackActions;
  opened: OpenedCollectionState;
}

export function TrackMenu({
  ctxMenu,
  player,
  dialogs,
  library,
  t,
  plugins,
  ratings,
  targets,
  menu,
  pages,
  trackActions,
  opened,
}: TrackMenuProps) {
  const { currentTrack, progressRef, durationRef, isPlayingRef } = player;
  const {
    setCardInfo,
    setCtxMenu,
    setNerdOpen,
    setTweakTrack,
    setScrobbleTrack,
    setTagTrack,
    setCreditsTrack,
    setFileTagsTrack,
    setUploadsAsk,
    libCollections,
    setNewCollectionFor,
    setPmOpen,
  } = dialogs;
  const { ctxMenuRef, ctxLiked, ctxRating } = menu;
  const { insertTrack, startRadio, blockTrackArtist } = trackActions;
  const { applyTrackRating } = ratings;
  const { historyRemoval, collectionRemoval, collectionPage } = opened;
  const inPage = collectionPage?.items.some((i) => i.id === ctxMenu.track.id);
  const { openTrackArtist, openTrackAlbum } = pages;
  const { pluginStates } = plugins;
  const { ctxPick, addTracksToCollection, addCurrentToPlaylist, saveForLater } = targets;
  const episode = isEpisode(ctxMenu.track);
  const uploaded = ctxMenu.track.upload !== undefined;
  // zdjęcie serca i usunięcie z konta mają w menu własne pozycje
  const skipped = [t.ctxRemoveFav, t.upDelete];
  const { userPlaylists, libAuthed } = library;
  const openShareCard = () => {
    if (!currentTrack) return;
    setCardInfo({
      id: currentTrack.id,
      title: currentTrack.title,
      artist: currentTrack.artist,
      duration: durationRef.current,
      position: progressRef.current,
      isPlaying: isPlayingRef.current,
      coverUrl: trackCover(currentTrack),
    });
  };
  return createPortal(
    <>
      <div
        className="ctx-menu-catcher"
        onClick={() => setCtxMenu(null)}
        onContextMenu={() => setCtxMenu(null)}
      />
      <div
        ref={ctxMenuRef}
        className="ctx-menu"
        role="menu"
        aria-label={ctxMenu.track.title || undefined}
        data-testid="track-ctx-menu"
        onKeyDown={(e) => {
          if (e.key === 'Tab') {
            e.preventDefault();
            setCtxMenu(null);
            return;
          }
          const items = Array.from(
            e.currentTarget.querySelectorAll<HTMLElement>('[role="menuitem"]')
          );
          const next = menuKeyIndex(
            e.key,
            items.indexOf(document.activeElement as HTMLElement),
            items.length
          );
          if (next === null) return;
          e.preventDefault();
          items[next]?.focus();
        }}
      >
        {ctxMenu.row && (
          <button
            role="menuitem"
            onClick={() => {
              ctxMenu.row?.dispatchEvent(
                new MouseEvent('click', { bubbles: true, cancelable: true, ctrlKey: true })
              );
              setCtxMenu(null);
            }}
          >
            {t.ctxSelect}
          </button>
        )}
        <button
          role="menuitem"
          onClick={() => {
            const track = ctxMenu.track;
            setCtxMenu(null);
            if (insertTrack(track, true))
              pushToast(
                t.ctxQueuedNext.replace('{title}', () => track.title),
                'success',
                2200
              );
          }}
        >
          {t.ctxPlayNext}
        </button>
        <button
          role="menuitem"
          onClick={() => {
            const track = ctxMenu.track;
            setCtxMenu(null);
            if (insertTrack(track, false))
              pushToast(
                t.ctxQueued.replace('{title}', () => track.title),
                'success',
                2200
              );
          }}
        >
          {t.ctxAddToQueue}
        </button>
        {episode && (
          <button
            role="menuitem"
            onClick={() => {
              const track = ctxMenu.track;
              setCtxMenu(null);
              void saveForLater(track);
            }}
          >
            {t.ctxSaveForLater}
          </button>
        )}
        {isYouTubeVideoId(ctxMenu.track.id) && !episode && !uploaded && (
          <button
            role="menuitem"
            onClick={() => {
              const track = ctxMenu.track;
              setCtxMenu(null);
              void startRadio(track);
            }}
          >
            {t.ctxRadio}
          </button>
        )}
        <button
          role="menuitem"
          onClick={() => {
            const track = ctxMenu.track;
            setCtxMenu(null);
            applyTrackRating(ctxLiked ? 'INDIFFERENT' : 'LIKE', track);
          }}
        >
          {ctxLiked ? t.ctxRemoveFav : t.save}
        </button>
        {isYouTubeVideoId(ctxMenu.track.id) && (
          <button
            role="menuitem"
            onClick={() => {
              const track = ctxMenu.track;
              setCtxMenu(null);
              applyTrackRating(nextLikeStatus(ctxRating, 'dislike'), track);
            }}
          >
            {ctxRating === 'DISLIKE' ? t.removeDislike : t.dislikeTrack}
          </button>
        )}
        {ctxMenu.track.historyToken && (
          <button
            role="menuitem"
            onClick={() => {
              const track = ctxMenu.track;
              setCtxMenu(null);
              void historyRemoval.run([track]);
            }}
          >
            {t.historyRemove}
          </button>
        )}
        {inPage && collectionRemoval && !skipped.includes(collectionRemoval.label) && (
          <button
            role="menuitem"
            onClick={() => {
              const track = ctxMenu.track;
              setCtxMenu(null);
              void collectionRemoval.run([track]);
            }}
          >
            {collectionRemoval.label}
          </button>
        )}
        {ctxMenu.track.upload && (
          <button
            role="menuitem"
            onClick={() => {
              setUploadsAsk([ctxMenu.track]);
              setCtxMenu(null);
            }}
          >
            {t.upDelete}
          </button>
        )}
        {inPage && collectionPage && collectionPage.collection.id !== DOWNLOADS_ID && (
          <button
            role="menuitem"
            onClick={() => {
              const track = ctxMenu.track;
              setCtxMenu(null);
              hideTrack(track, {
                ...collectionPage.collection,
                id: toPlainPlaylistId(collectionPage.collection.id),
              });
            }}
          >
            {t.ctxHideHere}
          </button>
        )}
        <button
          role="menuitem"
          onClick={() => {
            const track = ctxMenu.track;
            setCtxMenu(null);
            hideTrack(track);
          }}
        >
          {t.ctxHideEverywhere}
        </button>
        {ctxMenu.track.artist && (
          <button
            role="menuitem"
            onClick={() => {
              const track = ctxMenu.track;
              setCtxMenu(null);
              void blockTrackArtist(track);
            }}
          >
            {t.ctxBlockArtist}
          </button>
        )}
        {(!episode || showOf(ctxMenu.track)) && (
          <button
            role="menuitem"
            onClick={() => {
              const track = ctxMenu.track;
              setCtxMenu(null);
              void openTrackArtist(track);
            }}
          >
            {episode ? t.ctxGoToPodcast : t.ctxGoToArtist}
          </button>
        )}
        {!episode && (ctxMenu.track.albumId || isYouTubeVideoId(ctxMenu.track.id)) && (
          <button
            role="menuitem"
            onClick={() => {
              const track = ctxMenu.track;
              setCtxMenu(null);
              void openTrackAlbum(track);
            }}
          >
            {t.ctxGoToAlbum}
          </button>
        )}
        <div className="ctx-menu-sep" role="separator" />
        {ctxMenu.track.id === currentTrack?.id && (
          <button
            role="menuitem"
            onClick={() => {
              setCtxMenu(null);
              setNerdOpen((v) => !v);
            }}
          >
            {t.nerdStats}
          </button>
        )}
        {/* wgranego pliku nie otworzy nikt poza właścicielem konta */}
        {isYouTubeVideoId(ctxMenu.track.id) &&
          !uploaded &&
          (ctxMenu.at === undefined ? [undefined] : [undefined, ctxMenu.at]).map((sec) => (
            <button
              key={sec === undefined ? 'link' : 'link-at'}
              role="menuitem"
              onClick={() => {
                const id = ctxMenu.track.id;
                setCtxMenu(null);
                void copyTrackLink(id, sec).then((ok) =>
                  pushToast(ok ? t.linkCopied : t.linkCopyFailed, ok ? 'success' : 'error')
                );
              }}
            >
              {sec === undefined
                ? t.ctxCopyLink
                : t.ctxCopyLinkAt.replace('{time}', formatTime(sec))}
            </button>
          ))}
        {ctxMenu.track.id === currentTrack?.id && (
          <button
            role="menuitem"
            onClick={() => {
              setCtxMenu(null);
              openShareCard();
            }}
          >
            {t.shareCard}
          </button>
        )}
        {isNativeAudio() && isVideoTrackId(ctxMenu.track.id) && (
          <button
            role="menuitem"
            onClick={() => {
              setTweakTrack(ctxMenu.track);
              setCtxMenu(null);
            }}
          >
            {t.tweakTitle}
          </button>
        )}
        {(pluginStates['lastfm-scrobbler'] || pluginStates['listenbrainz-scrobbler']) &&
          isVideoTrackId(ctxMenu.track.id) && (
            <button
              role="menuitem"
              onClick={() => {
                setScrobbleTrack(ctxMenu.track);
                setCtxMenu(null);
              }}
            >
              {t.scrobbleFix}
            </button>
          )}
        {inPage && collectionPage?.collection.id === DOWNLOADS_ID ? (
          <button
            role="menuitem"
            onClick={() => {
              const { id } = ctxMenu.track;
              setCtxMenu(null);
              void saveCopies([id], t);
            }}
          >
            {t.dlExportOne}
          </button>
        ) : (
          isYouTubeVideoId(ctxMenu.track.id) && (
            <button
              role="menuitem"
              data-testid="ctx-download"
              onClick={() => {
                const track = ctxMenu.track;
                setCtxMenu(null);
                void downloadNow(track, t);
              }}
            >
              {t.ctxDownload}
            </button>
          )
        )}
        {isVideoTrackId(ctxMenu.track.id) && (
          <>
            {!episode && !uploaded && (
              <button
                role="menuitem"
                onClick={() => {
                  setCreditsTrack(ctxMenu.track);
                  setCtxMenu(null);
                }}
              >
                {t.ctxCredits}
              </button>
            )}
            <button
              role="menuitem"
              onClick={() => {
                setTagTrack(ctxMenu.track);
                setCtxMenu(null);
              }}
            >
              {t.ctxTags}
            </button>
            <div className="ctx-menu-label">{t.ctxCollections}</div>
            {lastFirst(libCollections, ctxMenu.last, (c) => `collection:${c.id}`).map((c) => (
              <button
                key={c.id}
                role="menuitem"
                onClick={() =>
                  ctxPick(`collection:${c.id}`, ctxMenu.track, () =>
                    addTracksToCollection(c, [ctxMenu.track])
                  )
                }
              >
                {collectionLabel(playlistShelf.get(), c)}
                {ctxMenu.added?.includes(`collection:${c.id}`) && (
                  <Check size={13} className="ctx-added-mark" role="img" aria-label={t.addedMark} />
                )}
              </button>
            ))}
            <button
              role="menuitem"
              onClick={() => {
                setNewCollectionFor([ctxMenu.track]);
                setCtxMenu(null);
              }}
            >
              {t.libNewCollection}
            </button>
          </>
        )}
        {isLocalTrackId(ctxMenu.track.id) && (
          <button
            role="menuitem"
            data-testid="ctx-file-tags"
            onClick={() => {
              setFileTagsTrack(ctxMenu.track);
              setCtxMenu(null);
            }}
          >
            {t.fileTags}
          </button>
        )}
        <div className="ctx-menu-label">{t.ctxAddToPlaylist}</div>
        {isLocalTrackId(ctxMenu.track.id) ||
        userPlaylists.filter((p) => isEditablePlaylist(p.id)).length === 0 ? (
          <div className="ctx-menu-empty">{t.ctxNoPlaylists}</div>
        ) : (
          lastFirst(
            userPlaylists.filter((p) => isEditablePlaylist(p.id)),
            ctxMenu.last,
            (p) => p.id
          ).map((p) => (
            <button
              key={p.id}
              role="menuitem"
              onClick={() =>
                ctxPick(p.id, ctxMenu.track, () => addCurrentToPlaylist(p, false, ctxMenu.track))
              }
            >
              {p.title}
              {ctxMenu.added?.includes(p.id) && (
                <Check size={13} className="ctx-added-mark" role="img" aria-label={t.addedMark} />
              )}
            </button>
          ))
        )}
        {libAuthed && (
          <button
            role="menuitem"
            onClick={() => {
              setCtxMenu(null);
              setPmOpen(true);
            }}
          >
            {t.pmOpen}
          </button>
        )}
      </div>
    </>,
    document.body
  );
}
