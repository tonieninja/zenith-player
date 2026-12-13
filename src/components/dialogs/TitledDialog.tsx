import type { ReactNode } from 'react';
import { X } from 'lucide-react';
import type { Strings } from '../../i18n';
import { ModalOverlay } from '../ui/ModalOverlay';

interface TitledDialogProps {
  title: string;
  onClose: () => void;
  /** Kliknięcie w tło w trakcie zapisu nie zamyka okna, krzyżyk zawsze. */
  onBackdrop?: () => void;
  t: Strings;
  children: ReactNode;
}

export function TitledDialog({
  title,
  onClose,
  onBackdrop = onClose,
  t,
  children,
}: TitledDialogProps) {
  return (
    <ModalOverlay onClick={onBackdrop} onEscape={onClose}>
      <div className="glass-modal-container" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>{title}</h2>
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
        <div className="modal-body np-modal-body">{children}</div>
      </div>
    </ModalOverlay>
  );
}
