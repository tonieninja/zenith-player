import { useState } from 'react';
import { Search } from 'lucide-react';
import type { LyricsResult, Track } from '../api/youtube';
import { translations, type Language } from '../i18n';
import { lyricsFix } from '../lyrics/fixes';
import { localizeLyricsReason } from '../lyrics/reasons';

/** Szukanie tekstu pod poprawionym tytułem i wykonawcą; pola startują z tego, czego szukano ostatnio. */
export function LyricsSearch({
  track,
  lyrics,
  lang,
  onSearch,
  onCancel,
}: {
  track: Pick<Track, 'id' | 'title' | 'artist'>;
  lyrics: LyricsResult | null;
  lang: Language;
  onSearch: (title: string, artist: string) => void;
  /** Podane, gdy tekst jest, a użytkownik szuka lepszego. */
  onCancel?: () => void;
}) {
  const t = translations[lang];
  const [title, setTitle] = useState(() => lyricsFix(track.id).title || track.title);
  const [artist, setArtist] = useState(() => lyricsFix(track.id).artist || track.artist);
  const offline = lyrics?.unreachable && lyrics.failures?.[0];

  return (
    <form
      className="lyrics-search"
      onSubmit={(e) => {
        e.preventDefault();
        if (title.trim()) onSearch(title.trim(), artist.trim());
      }}
    >
      <div className="lyrics-search-title">{onCancel ? t.lyricsSearch : t.lyricsNotAvailable}</div>
      <p className="lyrics-search-hint">
        {offline ? localizeLyricsReason(offline.reason, lang) : t.lyricsSearchHint}
      </p>
      <label>
        {t.libSortTitle}
        <input
          className="settings-text-input"
          value={title}
          maxLength={200}
          onChange={(e) => setTitle(e.target.value)}
        />
      </label>
      <label>
        {t.libSortArtist}
        <input
          className="settings-text-input"
          value={artist}
          maxLength={200}
          onChange={(e) => setArtist(e.target.value)}
        />
      </label>
      <div className="lyrics-search-actions">
        <button type="submit" className="lyrics-search-btn primary" disabled={!title.trim()}>
          <Search size={15} aria-hidden="true" />
          {t.tourSearchTitle}
        </button>
        {onCancel && (
          <button type="button" className="lyrics-search-btn" onClick={onCancel}>
            {t.pmCancel}
          </button>
        )}
      </div>
    </form>
  );
}
