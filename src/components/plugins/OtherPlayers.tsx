import { useEffect, useState } from 'react';
import type { Strings } from '../../i18n';
import {
  type OtherPlayer,
  otherPlayers,
  scrobbleApp,
  scrobbledApps,
} from '../../plugins/scrobbleData';
import { isMac } from '../../utils/auxWindow';
import { OptionRow, Switch } from '../ui/OptionRow';

/** Programy, których odsłuchy Zenith wysyła razem ze swoimi; wspólne dla Last.fm i ListenBrainz. */
export function OtherPlayers({ t }: { t: Strings }) {
  const [on, setOn] = useState(scrobbledApps);
  const [players, setPlayers] = useState<OtherPlayer[]>([]);
  useEffect(() => {
    if (isMac()) return;
    const look = () => void otherPlayers().then(setPlayers, () => undefined);
    look();
    const id = setInterval(look, 5000);
    return () => clearInterval(id);
  }, []);
  if (isMac()) return null;
  // wybrany program zostaje na liście także zamknięty, żeby dało się go wyłączyć
  const rows = new Map(Object.entries(on).map(([app, name]) => [app, { name, song: '' }]));
  for (const p of players)
    rows.set(p.app, { name: p.name, song: [p.artist, p.title].filter(Boolean).join(' – ') });
  return (
    <>
      <OptionRow
        label={t.scrobbleOthers}
        desc={rows.size ? t.scrobbleOthersDesc : t.scrobbleOthersEmpty}
      />
      {[...rows].map(([app, { name, song }]) => (
        <OptionRow key={app} label={name} desc={song}>
          <Switch
            on={app in on}
            label={name}
            onChange={() => setOn(scrobbleApp(app, name, !(app in on)))}
          />
        </OptionRow>
      ))}
    </>
  );
}
