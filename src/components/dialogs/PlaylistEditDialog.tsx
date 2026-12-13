import { useState } from 'react';
import { collectionOf } from '../../api/library';
import type { Track } from '../../api/youtube';
import type { Strings } from '../../i18n';
import { TitledDialog } from './TitledDialog';

export interface PlaylistEdit {
  mode: 'rename' | 'delete';
  pl: Track;
}

interface PlaylistEditDialogProps {
  edit: PlaylistEdit;
  onRename: (pl: Track, title: string) => Promise<void>;
  onDelete: (pl: Track) => Promise<void>;
  onClose: () => void;
  t: Strings;
}

export function PlaylistEditDialog({
  edit: { mode, pl },
  onRename,
  onDelete,
  onClose,
  t,
}: PlaylistEditDialogProps) {
  const [title, setTitle] = useState(pl.title);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const rename = mode === 'rename';
  // kolekcja jest tylko na tym komputerze, więc nie znika z YouTube Music
  const own = collectionOf(pl.id) !== null;
  const heading = own
    ? rename
      ? t.libRenameCollection
      : t.libDeleteCollection
    : rename
      ? t.renamePlaylist
      : t.deletePlaylist;

  const submit = async () => {
    if (busy || (rename && !title.trim())) return;
    setBusy(true);
    setFailed(false);
    try {
      await (rename ? onRename(pl, title.trim()) : onDelete(pl));
      onClose();
    } catch {
      setFailed(true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <TitledDialog title={heading} onClose={onClose} onBackdrop={() => !busy && onClose()} t={t}>
      {rename ? (
        <label className="np-field">
          <span className="np-field-label">{t.npTitle}</span>
          <input
            className="settings-text-input np-input"
            type="text"
            value={title}
            maxLength={150}
            autoFocus
            onChange={(e) => setTitle(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void submit();
            }}
            spellCheck={false}
          />
        </label>
      ) : (
        <p className="plugin-desc">
          {(own ? t.libDeleteConfirm : t.deletePlaylistConfirm).replace('{name}', () => pl.title)}
        </p>
      )}
      {failed && <div className="np-error">{t.playlistEditFailed}</div>}
      <div className="np-actions">
        <button className="np-cancel-btn" onClick={onClose}>
          {t.npCancel}
        </button>
        <button
          className={`np-create-btn${rename ? '' : ' danger'}`}
          disabled={busy || (rename && !title.trim())}
          onClick={() => void submit()}
        >
          {busy ? t.working : rename ? t.saveChanges : heading}
        </button>
      </div>
    </TitledDialog>
  );
}
