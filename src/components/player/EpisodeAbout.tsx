import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import { translations, type Language } from '../../i18n';
import { ExternalLink } from '../ui/ExternalLink';
import { TimedText } from './TimedText';

const LINK = /(https?:\/\/[^\s<>"]+[^\s<>".,;:!?)\]])/;

/** Opis odcinka podcastu: czasy rozdziałów przewijają, linki otwierają przeglądarkę. */
export function EpisodeAbout({
  id,
  lang,
  duration,
  onSeek,
}: {
  id: string;
  lang: Language;
  duration: number;
  onSeek: (t: number) => void;
}) {
  const t = translations[lang];
  const [about, setAbout] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const [tries, setTries] = useState(0);
  useEffect(() => {
    let live = true;
    invoke<string>('ytm_episode_about', { videoId: id, lang }).then(
      (text) => live && setAbout(text),
      () => live && setFailed(true)
    );
    return () => {
      live = false;
    };
  }, [id, lang, tries]);
  if (failed)
    return (
      <div className="up-next-empty">
        <p>{t.episodeAboutFailed}</p>
        <button
          type="button"
          className="np-cancel-btn"
          onClick={() => {
            setFailed(false);
            setTries((n) => n + 1);
          }}
        >
          {t.retry}
        </button>
      </div>
    );
  if (about === null) return <div className="up-next-empty">{t.episodeAboutLoading}</div>;
  if (!about) return <div className="up-next-empty">{t.episodeAboutEmpty}</div>;
  return (
    <p className="episode-about" tabIndex={0}>
      {about.split(LINK).map((part, i) =>
        i % 2 ? (
          <ExternalLink key={i} href={part}>
            {part}
          </ExternalLink>
        ) : (
          <TimedText key={i} text={part} duration={duration} onSeek={onSeek} />
        )
      )}
    </p>
  );
}
