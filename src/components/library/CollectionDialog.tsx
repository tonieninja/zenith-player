import { useState } from 'react';
import { saveCollection } from '../../api/library';
import { errorText, type Strings } from '../../i18n';
import { TitledDialog } from '../dialogs/TitledDialog';
import { pushToast } from '../Toast';

/** Nowa kolekcja na tym komputerze. */
export function CollectionDialog({
  onDone,
  onClose,
  t,
}: {
  onDone: (id: number, name: string) => void;
  onClose: () => void;
  t: Strings;
}) {
  const [name, setName] = useState('');
  const title = name.trim();
  return (
    <TitledDialog title={t.libNewCollection} onClose={onClose} t={t}>
      <form
        data-testid="collection-dialog"
        onSubmit={(e) => {
          e.preventDefault();
          if (title)
            void saveCollection(null, title).then(
              (id) => onDone(id, title),
              (err) => pushToast(errorText(t, err), 'error')
            );
        }}
      >
        <label className="np-field">
          <span className="np-field-label">{t.libCollectionName}</span>
          <input
            autoFocus
            className="settings-text-input np-input"
            value={name}
            maxLength={120}
            onChange={(e) => setName(e.target.value)}
          />
        </label>
        <div className="np-actions">
          <button type="button" className="np-cancel-btn" onClick={onClose}>
            {t.npCancel}
          </button>
          <button type="submit" className="np-create-btn" disabled={!title}>
            {t.libSave}
          </button>
        </div>
      </form>
    </TitledDialog>
  );
}
