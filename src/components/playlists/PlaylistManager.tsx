import { ChevronLeft, ListMusic, Music2, X } from 'lucide-react';
import { pushToast } from '../Toast';
import { ModalOverlay } from '../ui/ModalOverlay';
import { fill } from './format';
import { PlaylistImport } from './PlaylistImport';
import { PmActions } from './PmActions';
import { PmHead } from './PmHead';
import { PmSelbar } from './PmSelbar';
import { PmSide } from './PmSide';
import { PmTrackRow } from './PmTrackRow';
import { SpotifyExport } from './SpotifyDialogs';
import { type PlaylistManagerProps, usePlaylistManager } from './usePlaylistManager';
import './PlaylistManager.css';

export function PlaylistManager(props: PlaylistManagerProps) {
  const { lang, importLink, onClose, onChanged } = props;
  const pm = usePlaylistManager(props);
  const {
    t,
    setActiveId,
    details,
    detailState,
    partial,
    selected,
    busy,
    confirmDelete,
    setConfirmDelete,
    tracksRef,
    spotifyOpen,
    setSpotifyOpen,
    importOpen,
    setImportOpen,
    refreshLists,
    active,
    dirty,
    entries,
    keyOf,
    doDelete,
    rowActions,
    moving,
    grab,
    rowClass,
  } = pm;
  return (
    <ModalOverlay onClick={() => !dirty && onClose()} testId="playlist-manager-overlay">
      <div className="glass-modal-container pm-modal" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>{t.pmTitle}</h2>
          <button
            type="button"
            className="modal-close-icon"
            aria-label={t.winClose}
            title={t.winClose}
            onClick={onClose}
          >
            <X size={26} />
          </button>
        </div>
        <div className={`pm-body ${active ? 'has-active' : ''}`}>
          <PmSide pm={pm} />

          <section className="pm-main">
            {!active ? (
              <div className="pm-empty pm-empty-big">
                <Music2 size={34} />
                <span>{t.pmPick}</span>
              </div>
            ) : (
              <>
                <button className="pm-back" onClick={() => setActiveId(null)}>
                  <ChevronLeft size={16} /> {t.pmBack}
                </button>
                <PmHead pm={pm} active={active} />

                <PmActions pm={pm} active={active} />

                {entries.length > 0 && <PmSelbar pm={pm} active={active} />}

                <div ref={tracksRef} className={`pm-tracks${moving ? ' is-reordering' : ''}`}>
                  {detailState === 'loading' && (
                    <div className="pm-skeleton" aria-label={t.pmLoading}>
                      {Array.from({ length: 8 }, (_, i) => (
                        <span key={i} />
                      ))}
                    </div>
                  )}
                  {detailState === 'failed' && <div className="pm-empty">{t.pmLoadFailed}</div>}
                  {detailState === 'idle' && details && entries.length === 0 && (
                    <div className="pm-empty pm-empty-big">
                      <ListMusic size={34} />
                      <span>{t.pmEmptyTracks}</span>
                    </div>
                  )}
                  {entries.map((e, i) => {
                    const k = keyOf(e);
                    return (
                      <PmTrackRow
                        key={`${k}-${i}`}
                        entry={e}
                        index={i}
                        rowKey={k}
                        selected={selected.has(k)}
                        dragClass={rowClass(i)}
                        grab={grab}
                        canDrag={active.editable && !partial && Boolean(e.setVideoId)}
                        actions={rowActions}
                      />
                    );
                  })}
                </div>
              </>
            )}
          </section>
        </div>

        {confirmDelete && active && (
          <ModalOverlay
            label={t.pmDeleteYes}
            onClick={() => setConfirmDelete(false)}
            onEscape={() => setConfirmDelete(false)}
          >
            <div className="pm-dialog" onClick={(e) => e.stopPropagation()}>
              <p>{fill(t.pmDeleteConfirm, { name: active.title })}</p>
              <div className="pm-dialog-actions">
                <button className="pm-btn" autoFocus onClick={() => setConfirmDelete(false)}>
                  {t.pmCancel}
                </button>
                <button className="pm-btn pm-btn-danger" disabled={busy} onClick={doDelete}>
                  {t.pmDeleteYes}
                </button>
              </div>
            </div>
          </ModalOverlay>
        )}

        {spotifyOpen && active && (
          <SpotifyExport
            lang={lang}
            name={active.title}
            description={details?.description ?? ''}
            entries={entries}
            onClose={() => setSpotifyOpen(false)}
          />
        )}
        {importOpen && (
          <PlaylistImport
            lang={lang}
            initialLink={importLink}
            onClose={() => setImportOpen(false)}
            onImported={(name) => {
              pushToast(fill(t.pmSpotifyImported, { name }), 'success');
              void refreshLists();
              onChanged?.();
            }}
          />
        )}
      </div>
    </ModalOverlay>
  );
}
