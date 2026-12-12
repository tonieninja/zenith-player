import type { ReactNode } from 'react';
import { useWindowedList } from '../../hooks/useWindowedList';

export function WindowedList({
  count,
  className,
  role,
  scrollSelf,
  renderRow,
}: {
  count: number;
  className: string;
  role?: string;
  /** Lista sama się przewija, zamiast jechać z kontenerem nad nią. */
  scrollSelf?: boolean;
  renderRow: (index: number) => ReactNode;
}) {
  const w = useWindowedList(count, { scrollSelf });
  const rows: ReactNode[] = [];
  for (let i = w.start; i < w.end; i += 1) rows.push(renderRow(i));
  return (
    <div className={className} role={role} ref={w.listRef}>
      {w.padTop > 0 && (
        <div data-vspacer="" aria-hidden="true" style={{ height: w.padTop, flexShrink: 0 }} />
      )}
      {rows}
      {w.padBottom > 0 && (
        <div data-vspacer="" aria-hidden="true" style={{ height: w.padBottom, flexShrink: 0 }} />
      )}
    </div>
  );
}
