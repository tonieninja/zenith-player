import { useSyncExternalStore } from 'react';
import { translations, type Language } from '../i18n';
import { filtersSnapshot, subscribeFilters, unhideTrack } from '../plugins/hiddenTracks';

// ukryty utwór znika ze wszystkich list, więc jedyne miejsce, żeby go odzyskać, jest tutaj
export function HiddenTracksSetting({ lang }: { lang: Language }) {
  const t = translations[lang];
  const list = useSyncExternalStore(subscribeFilters, filtersSnapshot).hidden;
  if (!list.length) return null;
  return (
    <div className="settings-row-item local-files-row" data-testid="hidden-tracks">
      <span className="setting-label">{t.hiddenTracks}</span>
      {list.map((h) => {
        const name = h.artist ? `${h.artist} – ${h.title}` : h.title;
        const where = h.inTitle ? t.hiddenTracksIn.replace('{name}', () => h.inTitle ?? '') : '';
        return (
          <div key={`${h.id}-${h.in ?? ''}`} className="local-files-folder">
            <span title={name}>{name}</span>
            {where && <span className="local-files-n">{where}</span>}
            <button
              type="button"
              className="np-cancel-btn"
              aria-label={`${t.hiddenShelvesRestore}: ${name}`}
              onClick={() => unhideTrack(h)}
            >
              {t.hiddenShelvesRestore}
            </button>
          </div>
        );
      })}
    </div>
  );
}
