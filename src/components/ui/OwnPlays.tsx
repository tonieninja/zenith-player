import type { Track } from '../../api/youtube';
import { currentLang, currentT } from '../../i18n';
import { pluginManager } from '../../plugins';
import { ago } from '../../utils/ago';
import { useOwnPlays, type OwnPlays as Own } from '../../utils/ownPlays';

/** „12× • 3 dni temu” z historii na tym komputerze; puste, gdy utwór nie był grany. */
function PlaysLabel({ plays, last }: Own) {
  const lang = currentLang();
  if (!plays) return <span className="own-plays" />;
  const date = last && new Intl.DateTimeFormat(lang, { dateStyle: 'medium' }).format(last);
  const title = currentT()
    .ownPlays.replace('{n}', () => plays.toLocaleString(lang))
    .replace('{date}', () => date || '—');
  return (
    <span className="own-plays" title={title}>
      {plays.toLocaleString(lang)}×
      {!!last && <span className="own-plays-when"> • {ago(last, lang)}</span>}
    </span>
  );
}

function Counted({ track }: { track: Track }) {
  return <PlaysLabel {...(useOwnPlays(track) ?? { plays: 0, last: null })} />;
}

/** Wyłączona historia słuchania nic nie liczy, więc jej stare liczby tylko by myliły. */
export function OwnPlays({ track, own }: { track: Track; own?: Own }) {
  if (track.type !== 'track' || !pluginManager.isEnabled('play-history')) return null;
  return own ? <PlaysLabel {...own} /> : <Counted track={track} />;
}
