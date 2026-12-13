import type { ReactNode } from 'react';
import { ModalOverlay } from '../ui/ModalOverlay';

interface ConfirmDialogProps {
  title: string;
  text: string;
  testId: string;
  onClose: () => void;
  /** Przyciski odpowiedzi. */
  children: ReactNode;
}

export function ConfirmDialog({ title, text, testId, onClose, children }: ConfirmDialogProps) {
  return (
    <ModalOverlay onClick={onClose} onEscape={onClose} testId={testId}>
      <div className="glass-modal-container" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>{title}</h2>
        </div>
        <div className="modal-body np-modal-body">
          <p className="plugin-desc">{text}</p>
          <div className="np-actions">{children}</div>
        </div>
      </div>
    </ModalOverlay>
  );
}
