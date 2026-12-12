import { currentT } from '../../i18n';

export function ExplicitBadge({ on }: { on?: boolean }) {
  if (!on) return null;
  const label = currentT().explicit;
  return (
    <span className="explicit-badge" role="img" aria-label={label} title={label}>
      E
    </span>
  );
}
