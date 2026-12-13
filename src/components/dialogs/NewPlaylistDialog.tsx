import { useRef, useState } from 'react';
import { createPlaylist, type PlaylistPrivacy, SessionExpiredError } from '../../api/youtube';
import type { Language, Strings } from '../../i18n';
import {
  committedPlaylistDescription,
  committedPlaylistTitle,
  isCommitKey,
} from '../../utils/playlists';
import { TitledDialog } from './TitledDialog';

interface NewPlaylistDialogProps {
  open: boolean;
  onClose: () => void;
  onCreated: () => void;
  onSessionExpired: () => void;
  lang: Language;
  t: Strings;
}

/** Zamontowane na stałe, żeby wpisany tytuł i opis przetrwały zamknięcie okna. */
export function NewPlaylistDialog({
  open,
  onClose,
  onCreated,
  onSessionExpired,
  lang,
  t,
}: NewPlaylistDialogProps) {
  const [title, setTitle] = useState('');
  const titleRef = useRef<HTMLInputElement>(null);
  const [desc, setDesc] = useState('');
  const descRef = useRef<HTMLTextAreaElement>(null);
  const [privacy, setPrivacy] = useState<PlaylistPrivacy>('PRIVATE');
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);

  if (!open) {
    if (failed) setFailed(false);
    return null;
  }

  const submit = async () => {
    const name = committedPlaylistTitle(title, titleRef.current?.value);
    const about = committedPlaylistDescription(desc, descRef.current?.value);
    if (!name || busy) return;
    if (name !== title) setTitle(name);
    setBusy(true);
    setFailed(false);
    try {
      const id = await createPlaylist(name, about, privacy, lang);
      if (!id) throw new Error('no playlist id');
      onClose();
      setTitle('');
      setDesc('');
      setPrivacy('PRIVATE');
      onCreated();
    } catch (e) {
      if (e instanceof SessionExpiredError) onSessionExpired();
      setFailed(true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <TitledDialog title={t.newPlaylist} onClose={onClose} t={t}>
      <label className="np-field">
        <span className="np-field-label">{t.npTitle}</span>
        <input
          className="settings-text-input np-input"
          type="text"
          ref={titleRef}
          value={title}
          maxLength={150}
          autoFocus
          onChange={(e) => setTitle(e.target.value)}
          onKeyDown={(e) => {
            if (!isCommitKey(e.nativeEvent)) return;
            e.preventDefault();
            setTitle(e.currentTarget.value);
            void submit();
          }}
          spellCheck={false}
        />
      </label>
      <label className="np-field">
        <span className="np-field-label">{t.npDesc}</span>
        <textarea
          className="settings-text-input np-input np-textarea"
          ref={descRef}
          value={desc}
          maxLength={5000}
          rows={3}
          onChange={(e) => setDesc(e.target.value)}
          spellCheck={false}
        />
      </label>
      <div className="np-field">
        <span className="np-field-label">{t.npPrivacy}</span>
        <div className="np-privacy-group">
          {(
            [
              ['PRIVATE', t.npPrivate],
              ['UNLISTED', t.npUnlisted],
              ['PUBLIC', t.npPublic],
            ] as [PlaylistPrivacy, string][]
          ).map(([value, label]) => (
            <button
              key={value}
              className={`np-privacy-pill ${privacy === value ? 'active' : ''}`}
              onClick={() => setPrivacy(value)}
            >
              {label}
            </button>
          ))}
        </div>
      </div>
      {failed && <div className="np-error">{t.npError}</div>}
      <div className="np-actions">
        <button className="np-cancel-btn" onClick={onClose}>
          {t.npCancel}
        </button>
        <button
          className="np-create-btn"
          disabled={!title.trim() || busy}
          onClick={() => void submit()}
        >
          {busy ? t.npCreating : t.npCreate}
        </button>
      </div>
    </TitledDialog>
  );
}
