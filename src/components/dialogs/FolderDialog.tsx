import { useState } from 'react';
import type { Strings } from '../../i18n';
import { addFolder, moveToFolder, playlistShelf, renameFolder } from '../../utils/playlists';
import { Select } from '../ui/Select';
import { TitledDialog } from './TitledDialog';

export type FolderEdit =
  { mode: 'move'; plId: string } | { mode: 'rename'; folderId: string; name: string };

const NEW_FOLDER = '__new';

interface FolderDialogProps {
  edit: FolderEdit;
  onClose: () => void;
  t: Strings;
}

export function FolderDialog({ edit, onClose, t }: FolderDialogProps) {
  const shelf = playlistShelf.useValue();
  const [name, setName] = useState(edit.mode === 'rename' ? edit.name : '');
  const [target, setTarget] = useState(
    edit.mode === 'move' ? (playlistShelf.get().assign[edit.plId] ?? '') : ''
  );
  const named = edit.mode === 'rename' || target === NEW_FOLDER;

  const submit = () => {
    if (edit.mode === 'rename') {
      if (name.trim()) playlistShelf.set(renameFolder(shelf, edit.folderId, name));
    } else if (target === NEW_FOLDER) {
      if (!name.trim()) return;
      const [withNew, id] = addFolder(shelf, name);
      playlistShelf.set(moveToFolder(withNew, edit.plId, id));
    } else {
      playlistShelf.set(moveToFolder(shelf, edit.plId, target || null));
    }
    onClose();
  };

  return (
    <TitledDialog
      title={edit.mode === 'rename' ? t.renameFolder : t.moveToFolder}
      onClose={onClose}
      t={t}
    >
      {edit.mode === 'move' && (
        <label className="np-field">
          <span className="np-field-label">{t.folder}</span>
          <Select
            value={target}
            ariaLabel={t.folder}
            options={[
              { value: '', label: t.noFolder },
              ...shelf.folders.map((f) => ({ value: f.id, label: f.name })),
              { value: NEW_FOLDER, label: t.newFolder },
            ]}
            onChange={(v) => setTarget(String(v))}
          />
        </label>
      )}
      {named && (
        <label className="np-field">
          <span className="np-field-label">{t.folderName}</span>
          <input
            className="settings-text-input np-input"
            type="text"
            value={name}
            maxLength={80}
            autoFocus
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') submit();
            }}
            spellCheck={false}
          />
        </label>
      )}
      <p className="plugin-desc">{t.folderLocalHint}</p>
      <div className="np-actions">
        <button className="np-cancel-btn" onClick={onClose}>
          {t.npCancel}
        </button>
        <button className="np-create-btn" disabled={named && !name.trim()} onClick={submit}>
          {t.saveChanges}
        </button>
      </div>
    </TitledDialog>
  );
}
