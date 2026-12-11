import { Moon } from 'lucide-react';
import { useEffect, useState, useSyncExternalStore } from 'react';
import { PopoverMenu, type PopoverItem } from '../ui/PopoverMenu';
import {
  SLEEP_TIMER_OPTIONS,
  getSleep,
  setSleep,
  sleepInMinutes,
  sleepSecondsLeft,
  subscribeSleep,
  type Sleep,
} from '../../plugins/sleepTimer';

export function sleepLabel(sleep: Sleep, t: Record<string, string>): string {
  if (sleep?.kind === 'time')
    return t.sleepStopsIn.replace('{n}', () => String(Math.ceil(sleepSecondsLeft() / 60)));
  if (sleep?.kind === 'track') return t.sleepStopsAfterTrack;
  if (sleep?.kind === 'queue') return t.sleepStopsAtQueueEnd;
  return t['pluginName_sleep-timer'];
}

export function SleepTimerButton({ t }: { t: Record<string, string> }) {
  const sleep = useSyncExternalStore(subscribeSleep, getSleep);
  const [, redraw] = useState(0);
  useEffect(() => {
    if (sleep?.kind !== 'time') return;
    // minuty na przycisku zmieniają się co 60 s, więc odświeżenie co 5 s spóźnia je najwyżej o tyle
    const id = window.setInterval(() => redraw((n) => n + 1), 5000);
    return () => window.clearInterval(id);
  }, [sleep]);
  const items: PopoverItem[] = [
    ...SLEEP_TIMER_OPTIONS.map((m) => ({
      key: `m${m}`,
      label: `${m} ${t.minutesShort}`,
      onSelect: () => sleepInMinutes(m),
    })),
    { key: 'track', label: t.sleepAfterTrack, onSelect: () => setSleep({ kind: 'track' }) },
    { key: 'queue', label: t.sleepAtQueueEnd, onSelect: () => setSleep({ kind: 'queue' }) },
    ...(sleep
      ? [{ key: 'off', label: t.sleepOff, danger: true, onSelect: () => setSleep(null) }]
      : []),
  ];
  return (
    <PopoverMenu
      triggerClassName={`extra-icon-btn sleep-btn${sleep ? ' active' : ''}`}
      ariaLabel={sleepLabel(sleep, t)}
      trigger={
        <>
          <Moon size={20} fill={sleep ? 'currentColor' : 'none'} />
          {sleep?.kind === 'time' && (
            <span className="sleep-left" aria-hidden>
              {Math.ceil(sleepSecondsLeft() / 60)}
            </span>
          )}
        </>
      }
      items={items}
    />
  );
}
