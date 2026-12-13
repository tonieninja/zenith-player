import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import type { Track } from '../api/youtube';
import { translations, type Language } from '../i18n';
import { TitledDialog } from './dialogs/TitledDialog';

type Credits = { title: string; names: string[] }[];

/** Wykonawcy, autorzy, producenci i wytwórnia, jak podaje je YouTube Music. */
export function CreditsDialog({
  lang,
  track,
  onClose,
}: {
  lang: Language;
  track: Track;
  onClose: () => void;
}) {
  const t = translations[lang];
  const [credits, setCredits] = useState<Credits | 'failed' | null>(null);
  useEffect(() => {
    let live = true;
    invoke<Credits>('ytm_credits', { videoId: track.id, lang }).then(
      (c) => live && setCredits(c),
      () => live && setCredits('failed')
    );
    return () => {
      live = false;
    };
  }, [track.id, lang]);
  const message =
    credits === null
      ? t.loadingMore
      : credits === 'failed'
        ? t.loadFailed
        : credits.length
          ? null
          : t.creditsEmpty;
  return (
    <TitledDialog title={t.ctxCredits} onClose={onClose} t={t}>
      <p className="plugin-desc">
        {track.title} • {track.artist}
      </p>
      {message ? (
        <p role="status">{message}</p>
      ) : (
        <dl className="credits">
          {(credits as Credits).map((c) => (
            <div key={c.title}>
              <dt>{c.title}</dt>
              {c.names.map((n) => (
                <dd key={n}>{n}</dd>
              ))}
            </div>
          ))}
        </dl>
      )}
    </TitledDialog>
  );
}
