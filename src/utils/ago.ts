import type { Language } from '../i18n';

const MIN = 60_000;
const DAY = 24 * 60 * MIN;
const UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
  ['year', 365],
  ['month', 30],
  ['week', 7],
  ['day', 1],
];

/** „3 dni temu”, „wczoraj”; dni liczy po kalendarzu, a nie co 24 godziny. */
export function ago(at: number, lang: Language, now = Date.now()): string {
  const fmt = new Intl.RelativeTimeFormat(lang, { numeric: 'auto', style: 'short' });
  const days = Math.round(
    (new Date(now).setHours(0, 0, 0, 0) - new Date(at).setHours(0, 0, 0, 0)) / DAY
  );
  const mins = Math.max(0, Math.floor((now - at) / MIN));
  if (days <= 0)
    return mins < 60 ? fmt.format(-mins, 'minute') : fmt.format(-Math.floor(mins / 60), 'hour');
  const [unit, size] = UNITS.find(([, n]) => days >= n)!;
  return fmt.format(-Math.floor(days / size), unit);
}
