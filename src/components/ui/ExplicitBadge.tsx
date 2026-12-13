import { Star } from 'lucide-react';
import { currentT } from '../../i18n';

/** Znaczek „E” przed wykonawcą, jak w YouTube Music. */
export function ExplicitBadge({ on }: { on?: boolean }) {
  if (!on) return null;
  const label = currentT().explicit;
  return (
    <span className="explicit-badge" role="img" aria-label={label} title={label}>
      E
    </span>
  );
}

/** Gwiazdka przy propozycji wplecionej w losowanie; spoza listy, której użytkownik słucha. */
export function SuggestedBadge({ on }: { on?: boolean }) {
  if (!on) return null;
  const label = currentT().queueSuggested;
  return (
    <span className="suggested-badge" role="img" aria-label={label} title={label}>
      <Star size={12} fill="currentColor" aria-hidden />
    </span>
  );
}
