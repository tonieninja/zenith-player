import { useEffect, useState } from 'react';
import type { Strings } from '../i18n';
import { ModalOverlay } from './ui/ModalOverlay';

// osobny kawałek paczki: start go nie wczytuje, a wersja portable bez plików obok i tak ma teksty w sobie
const loadTexts = () =>
  Promise.all([
    import('../../NOTICE?raw'),
    import('../../THIRD_PARTY_NOTICES.md?raw'),
    import('../../LICENSE?raw'),
    import('../../src-tauri/src/romanize/LICENSE?raw'),
    import('virtual:library-licenses'),
  ]).then((files) => files.flatMap((f) => f.default));

export function LicenseDialog({ t, onClose }: { t: Strings; onClose: () => void }) {
  const [texts, setTexts] = useState<string[]>([]);

  useEffect(() => {
    let alive = true;
    void loadTexts().then((loaded) => alive && setTexts(loaded));
    return () => {
      alive = false;
    };
  }, []);

  return (
    <ModalOverlay onClick={onClose} onEscape={onClose} testId="license-dialog">
      <div className="glass-modal-container license-modal" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>{t.licenseTitle}</h2>
        </div>
        <div className="modal-body">
          {texts.map((text, i) => (
            <pre key={i} className="license-text">
              {text}
            </pre>
          ))}
          <div className="np-actions">
            <button type="button" className="np-cancel-btn" onClick={onClose}>
              {t.winClose}
            </button>
          </div>
        </div>
      </div>
    </ModalOverlay>
  );
}
