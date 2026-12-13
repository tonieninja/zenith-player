import type { ComponentProps } from 'react';
import { useActiveLyricLine } from '../../lyrics/active';
import { SyncedLyricsRail } from '../SyncedLyricsRail';

/** Osobny komponent, żeby zmiana linii przerysowała tylko tekst. */
export function PlayerLyricsRail(props: Omit<ComponentProps<typeof SyncedLyricsRail>, 'idx'>) {
  const idx = useActiveLyricLine();
  return <SyncedLyricsRail {...props} idx={idx} />;
}
