import { useEffect, useState } from 'react';
import { localeOf, translations, type Language } from '../../i18n';
import { fetchVotes, type Votes } from '../../plugins/dislikeCount';

export function VoteCounts({ id, lang }: { id: string; lang: Language }) {
  const [votes, setVotes] = useState<{ id: string; votes: Votes | null } | null>(null);

  useEffect(() => {
    let alive = true;
    void fetchVotes(id).then((v) => alive && setVotes({ id, votes: v }));
    return () => {
      alive = false;
    };
  }, [id]);

  const shown = votes?.id === id ? votes.votes : null;
  const n = new Intl.NumberFormat(localeOf(lang), { notation: 'compact' });
  // wiersz stoi też w trakcie wczytywania, żeby przyciski pod nim nie skakały przy każdym utworze
  return (
    <div className="player-view-votes">
      {shown &&
        translations[lang].voteCounts
          .replace('{likes}', () => n.format(shown.likes))
          .replace('{dislikes}', () => n.format(shown.dislikes))}
    </div>
  );
}
