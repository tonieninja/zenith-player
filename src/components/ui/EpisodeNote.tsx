import type { Track } from '../../api/youtube';
import { currentT } from '../../i18n';
import { useMinutesLeft } from '../../utils/episodes';

/** Dopisek odcinka po nazwie audycji: data, długość i ile zostało. */
export function EpisodeNote({ track, timed }: { track: Track; timed?: boolean }) {
  const left = useMinutesLeft(track.id);
  if (track.show === undefined) return null;
  const t = currentT();
  // wiersz z kolumną czasu pokazałby długość dwa razy
  const note = timed && track.durationSec ? track.note?.split(' • ')[0] : track.note;
  const heard =
    left === null ? '' : left ? t.episodeLeft.replace('{n}', String(left)) : t.episodeHeard;
  return (
    <>
      {note && ` • ${note}`}
      {heard && <span className="episode-heard"> • {heard}</span>}
    </>
  );
}
