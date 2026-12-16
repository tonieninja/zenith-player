import type { RelatedResult, Track } from '../../api/youtube';
import type { Strings } from '../../i18n';
import { UpNextItem } from './UpNextItem';

interface RelatedPanelProps {
  related: RelatedResult | null;
  loading: boolean;
  failed: boolean;
  t: Strings;
  onRetry: () => void;
  onPick: (item: Track, from: string, items: Track[]) => void;
}

export function RelatedPanel({ related, loading, failed, t, onRetry, onPick }: RelatedPanelProps) {
  if (loading) return <div className="up-next-empty">{t.loadingRelated}</div>;
  if (failed)
    return (
      <div className="up-next-empty">
        <p>{t.loadFailed}</p>
        <button type="button" className="primary-action-btn" onClick={onRetry}>
          {t.retry}
        </button>
      </div>
    );
  if (!related || (related.sections.length === 0 && !related.about))
    return <div className="up-next-empty">{t.relatedEmpty}</div>;
  return (
    <div className="related-panel">
      {related.sections.map((section, at) => (
        <section key={`${section.title}-${at}`} className="related-section">
          <h2 className="related-section-title">{section.title}</h2>
          {section.items.slice(0, 8).map((item, i) => (
            <UpNextItem
              key={item.id}
              track={item}
              index={i}
              onPlay={() => onPick(item, section.title, section.items)}
            />
          ))}
        </section>
      ))}
      {related.about && (
        <section className="related-section">
          <h2 className="related-section-title">{t.aboutArtist}</h2>
          <p className="related-about-text">{related.about}</p>
        </section>
      )}
    </div>
  );
}
