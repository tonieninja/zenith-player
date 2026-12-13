import { useEffect, useState } from 'react';
import { X } from 'lucide-react';
import type { Track } from '../api/youtube';
import { translations, type Language } from '../i18n';
import {
  getScrobbleFix,
  saveScrobbleFix,
  scrobblePreview,
  type ScrobbleFix,
} from '../plugins/scrobbleData';
import { ModalOverlay } from './ui/ModalOverlay';

/** Pod jaką nazwą ten utwór trafia do Last.fm i ListenBrainz. */
export function ScrobbleFixDialog({
  lang,
  track,
  onClose,
}: {
  lang: Language;
  track: Track;
  onClose: () => void;
}) {
  const t = translations[lang];
  const [fix, setFix] = useState(() => getScrobbleFix(track.id));
  const [auto, setAuto] = useState<ScrobbleFix>({});
  useEffect(() => {
    let live = true;
    scrobblePreview(track).then(
      (p) => live && setAuto(p),
      () => undefined
    );
    return () => {
      live = false;
    };
  }, [track]);
  const save = (next: ScrobbleFix) => {
    saveScrobbleFix(track.id, next);
    onClose();
  };
  const fields = [
    ['track', t.npTitle],
    ['artist', t.typeArtist],
    ['album', t.typeAlbum],
  ] as const;

  return (
    <ModalOverlay onClick={onClose} onEscape={onClose} testId="scrobble-fix">
      <div className="glass-modal-container lib-dialog" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2 title={track.title}>{track.title}</h2>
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
        <form
          className="modal-body lib-form"
          onSubmit={(e) => {
            e.preventDefault();
            save(fix);
          }}
        >
          <p className="plugin-desc">{t.scrobbleFixDesc}</p>
          {fields.map(([key, label]) => (
            <label key={key} className="np-field">
              <span className="np-field-label">{label}</span>
              <input
                className="settings-text-input np-input"
                type="text"
                value={fix[key] ?? ''}
                placeholder={auto[key]}
                maxLength={300}
                spellCheck={false}
                onChange={(e) => setFix({ ...fix, [key]: e.target.value })}
              />
            </label>
          ))}
          <div className="np-actions">
            <button type="button" className="np-cancel-btn" onClick={() => save({})}>
              {t.tweakReset}
            </button>
            <button type="submit" className="np-create-btn">
              {t.tweakSave}
            </button>
          </div>
        </form>
      </div>
    </ModalOverlay>
  );
}
