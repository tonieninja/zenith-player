import { useEffect, useState } from 'react';
import { readFileTags, saveFileTags, type FileTags } from '../../api/localLibrary';
import type { Track } from '../../api/youtube';
import { errorText, type Strings } from '../../i18n';
import { TitledDialog } from '../dialogs/TitledDialog';

const number = (v: string, max: number) => {
  const n = parseInt(v.replace(/\D/g, ''), 10);
  return n > 0 ? Math.min(n, max) : null;
};

/** Tagi zapisane w pliku z dysku; oryginał zmienia się dopiero po „Zapisz”. */
export function FileTagsDialog({
  track,
  onSaved,
  onClose,
  t,
}: {
  track: Track;
  onSaved: (track: Track) => void;
  onClose: () => void;
  t: Strings;
}) {
  const [tags, setTags] = useState<FileTags | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  useEffect(() => {
    readFileTags(track.id).then(setTags, (e) => setError(errorText(t, e)));
  }, [track.id, t]);

  const text = (key: 'title' | 'artist' | 'album' | 'genre', label: string) => (
    <label className="np-field">
      <span className="np-field-label">{label}</span>
      <input
        className="settings-text-input np-input"
        type="text"
        value={tags?.[key] ?? ''}
        maxLength={300}
        disabled={!tags}
        autoFocus={key === 'title'}
        onChange={(e) => tags && setTags({ ...tags, [key]: e.target.value })}
        spellCheck={false}
      />
    </label>
  );
  const count = (key: 'year' | 'track', label: string, max: number) => (
    <label className="np-field">
      <span className="np-field-label">{label}</span>
      <input
        className="settings-text-input np-input"
        type="text"
        inputMode="numeric"
        value={tags?.[key] ?? ''}
        disabled={!tags}
        onChange={(e) => tags && setTags({ ...tags, [key]: number(e.target.value, max) })}
      />
    </label>
  );

  const submit = async () => {
    if (!tags || busy) return;
    setBusy(true);
    setError('');
    try {
      onSaved(await saveFileTags(track.id, tags));
      onClose();
    } catch (e) {
      setError(`${t.fileTagsFailed} ${errorText(t, e)}`);
      setBusy(false);
    }
  };

  return (
    <TitledDialog title={t.fileTags} onClose={onClose} onBackdrop={() => !busy && onClose()} t={t}>
      <form
        className="file-tags"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        {text('title', t.npTitle)}
        {text('artist', t.typeArtist)}
        {text('album', t.typeAlbum)}
        {text('genre', t.smartGenre)}
        {count('year', t.fileTagsYear, 9999)}
        {count('track', t.fileTagsTrack, 999)}
        <p className="plugin-desc">{t.fileTagsHint}</p>
        {error && (
          <div className="np-error" role="alert">
            {error}
          </div>
        )}
        <div className="np-actions">
          <button type="button" className="np-cancel-btn" onClick={onClose}>
            {t.npCancel}
          </button>
          <button type="submit" className="np-create-btn" disabled={!tags || busy}>
            {busy ? t.working : t.saveChanges}
          </button>
        </div>
      </form>
    </TitledDialog>
  );
}
