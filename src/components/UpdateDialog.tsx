import { openUrl } from '@tauri-apps/plugin-opener';
import { translations, type Language } from '../i18n';
import { GITHUB_REPO } from '../utils/appUpdate';
import { ModalOverlay } from './ui/ModalOverlay';

/** `restart` – pobrana w tle, `install` – podpisana do pobrania, `link` – tylko strona wydania (rpm). */
export type UpdateOffer = {
  tag: string;
  notes?: string | null;
  action: 'restart' | 'install' | 'link';
  url?: string;
};

const SHOWN_KEY = 'zenith_update_shown';
// okno pokazuje się raz na wersję; kolejne sprawdzenia przypominają już tylko dymkiem
export const updateShown = (tag: string) => localStorage.getItem(SHOWN_KEY) === tag;
export const markUpdateShown = (tag: string) => localStorage.setItem(SHOWN_KEY, tag);

export const updateNotes = (notes?: string | null) =>
  (notes ?? '')
    .split(/\r?\n/)
    .map((l) => l.replace(/^\s*[-*]\s+/, '').trim())
    .filter(Boolean)
    .slice(0, 8);

export function UpdateDialog({
  offer,
  lang,
  onAction,
  onClose,
}: {
  offer: UpdateOffer;
  lang: Language;
  onAction: () => void;
  onClose: () => void;
}) {
  const t = translations[lang];
  const notes = updateNotes(offer.notes);
  return (
    <ModalOverlay onClick={onClose} onEscape={onClose} testId="update-dialog">
      <div className="glass-modal-container" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>{t.updateDialogTitle.replace('{tag}', () => offer.tag)}</h2>
        </div>
        <div className="modal-body np-modal-body">
          {offer.action === 'restart' && (
            <p className="plugin-desc">{t.updateStaged.replace('{tag}', () => offer.tag)}</p>
          )}
          {notes.length > 0 && (
            <>
              <h3 className="update-notes-title">{t.updateWhatsNew}</h3>
              <ul className="update-notes">
                {notes.map((n, i) => (
                  <li key={i}>{n}</li>
                ))}
              </ul>
            </>
          )}
          <div className="np-actions">
            <button type="button" className="np-cancel-btn" onClick={onClose}>
              {t.updateLater}
            </button>
            <button
              type="button"
              className="np-cancel-btn"
              onClick={() =>
                void openUrl(`https://github.com/${GITHUB_REPO}/blob/main/CHANGELOG.md`)
              }
            >
              {t.updateChangelog}
            </button>
            <button type="button" className="np-create-btn" onClick={onAction}>
              {offer.action === 'restart'
                ? t.updateRestart
                : offer.action === 'install'
                  ? t.updateNow
                  : t.updateDownload}
            </button>
          </div>
        </div>
      </div>
    </ModalOverlay>
  );
}
