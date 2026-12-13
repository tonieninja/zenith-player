import { useEffect, useState } from 'react';
import { X } from 'lucide-react';
import { artistRadioId, MAX_SEEDS } from '../api/ownMixes';
import { searchFilterPage, type Track } from '../api/youtube';
import { translations, type Language } from '../i18n';
import { coverAttrs } from '../utils/covers';
import { TitledDialog } from './dialogs/TitledDialog';
import { RangeRow } from './ui/OptionRow';

// filtr wyszukiwania YouTube Music „Wykonawcy” (ten sam zapis co filtr utworów)
const ARTISTS_PARAMS = 'EgWKAQIgAWoKEAMQBBAJEAoQBQ==';

/** Radio z kilku wykonawców: kogo bierze, ile w nim znanych utworów i jak bardzo odbiega od wybranych. */
export function ArtistRadioDialog({
  lang,
  first,
  onStart,
  onClose,
}: {
  lang: Language;
  first: Track[];
  onStart: (radio: Track) => void;
  onClose: () => void;
}) {
  const t = translations[lang];
  const [seeds, setSeeds] = useState(first);
  const [query, setQuery] = useState('');
  const [found, setFound] = useState<Track[]>([]);
  const [known, setKnown] = useState(1);
  const [varied, setVaried] = useState(1);
  const asked = query.trim();
  useEffect(() => {
    if (!asked) return;
    let live = true;
    const timer = window.setTimeout(() => {
      searchFilterPage(asked, ARTISTS_PARAMS, lang).then(
        (r) => live && setFound(r.items.filter((x) => x.type === 'artist')),
        () => live && setFound([])
      );
    }, 250);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [asked, lang]);
  const shown = asked ? found.filter((f) => !seeds.some((s) => s.id === f.id)).slice(0, 6) : [];
  const start = () => {
    const ids = seeds.map((s) => s.id);
    onStart({
      id: artistRadioId(ids, known, varied),
      type: 'playlist',
      title: `${t.artistRadio}: ${seeds.map((s) => s.title).join(', ')}`,
      artist: '',
      cover: seeds[0].cover,
    });
  };
  return (
    <TitledDialog title={t.radioMany} onClose={onClose} t={t}>
      <p className="plugin-desc">{t.radioManyDesc}</p>
      {seeds.length > 0 && (
        <div className="radio-seeds">
          {seeds.map((s) => (
            <button
              key={s.id}
              type="button"
              className="np-cancel-btn"
              aria-label={`${t.baRemove}: ${s.title}`}
              onClick={() => setSeeds((l) => l.filter((x) => x.id !== s.id))}
            >
              {s.title} <X size={14} aria-hidden />
            </button>
          ))}
        </div>
      )}
      {seeds.length < MAX_SEEDS && (
        <input
          className="lib-input"
          type="search"
          autoFocus
          placeholder={t.radioAddArtist}
          aria-label={t.radioAddArtist}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
      )}
      {seeds.length < MAX_SEEDS &&
        shown.map((a) => (
          <button
            key={a.id}
            type="button"
            className="search-suggest-row"
            onClick={() => {
              setSeeds((l) => [...l, a]);
              setQuery('');
            }}
          >
            <img alt="" className="search-suggest-cover round" {...coverAttrs(a, 'thumb')} />
            <span className="search-suggest-text">{a.title}</span>
          </button>
        ))}
      <RangeRow
        label={t.radioKnown}
        value={known}
        min={0}
        max={2}
        shown={[t.radioKnown0, t.radioKnown1, t.radioKnown2][known]}
        onChange={setKnown}
      />
      <RangeRow
        label={t.radioVaried}
        value={varied}
        min={0}
        max={2}
        shown={[t.radioVaried0, t.radioVaried1, t.radioVaried2][varied]}
        onChange={setVaried}
      />
      <button type="button" className="np-create-btn" disabled={!seeds.length} onClick={start}>
        {t.radioStart}
      </button>
    </TitledDialog>
  );
}
