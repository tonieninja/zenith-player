import { useEffect, useState } from 'react';

/** Czynność bez cofnięcia: pierwszy klik tylko uzbraja przycisk na 3 s, drugi ją wykonuje. */
export function ArmedButton({
  label,
  armedLabel,
  onConfirm,
}: {
  label: string;
  armedLabel: string;
  onConfirm: () => void;
}) {
  const [armed, setArmed] = useState(false);
  useEffect(() => {
    if (!armed) return;
    const id = window.setTimeout(() => setArmed(false), 3000);
    return () => window.clearTimeout(id);
  }, [armed]);
  return (
    <button
      type="button"
      className={`np-cancel-btn${armed ? ' is-armed' : ''}`}
      onClick={() => {
        setArmed(!armed);
        if (armed) onConfirm();
      }}
    >
      {armed ? armedLabel : label}
    </button>
  );
}
