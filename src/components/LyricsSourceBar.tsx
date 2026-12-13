import { ChevronDown, Settings2, Star } from 'lucide-react';
import type { LyricsProvider, LyricsResult } from '../api/youtube';
import { translations, type Language } from '../i18n';
import { localizeLyricsReason } from '../lyrics/reasons';
import { PopoverMenu, type PopoverItem } from './ui/PopoverMenu';

type Props = {
  providers: LyricsProvider[];
  selected: LyricsProvider;
  lyrics: LyricsResult | null;
  loading: boolean;
  top?: LyricsProvider;
  lang: Language;
  onSelect: (p: LyricsProvider) => void;
  onSearch: () => void;
  onManage: () => void;
};

export function LyricsSourceBar({
  providers,
  selected,
  lyrics,
  loading,
  top,
  lang,
  onSelect,
  onSearch,
  onManage,
}: Props) {
  const t = translations[lang];
  const name = (p: string) => (p === 'File' ? t.lyricsFromFile : p);
  const shown = !loading && lyrics?.provider && lyrics.provider !== 'Auto' ? lyrics.provider : null;
  const title = name(shown ?? (selected === 'Auto' ? t.lyrics : selected));
  const missed = new Map((lyrics?.failures ?? []).map((f) => [f.provider, f.reason]));
  const items: PopoverItem[] = providers.map((p) => {
    const reason = missed.get(p);
    const inUse = selected === 'Auto' && p === shown;
    return {
      key: p,
      section: t.lyricsSources,
      label: name(p),
      hint: [
        p === top && t.lyricsSourceTop,
        inUse && t.lyricsInUse,
        reason && localizeLyricsReason(reason, lang),
      ]
        .filter(Boolean)
        .join(' • '),
      mark: selected === p ? t.lyricsSourceChosen : undefined,
      onSelect: () => onSelect(p),
    };
  });
  items.push({ key: 'search', section: t.lyricsWrong, label: t.lyricsSearch, onSelect: onSearch });

  return (
    <div className="lyrics-provider-header">
      <PopoverMenu
        align="left"
        ariaLabel={`${t.lyricsSources}: ${title}`}
        triggerClassName="lyrics-provider-trigger"
        items={items}
        trigger={
          <>
            <span className="lyrics-provider-heading" aria-live="polite">
              <span key={title} className="lyrics-provider-title">
                {shown && shown === top && (
                  <Star size={12} className="lyrics-provider-star" aria-label={t.lyricsSourceTop} />
                )}
                {title}
              </span>
              {shown && lyrics?.upgradedFrom && (
                <span className="lyrics-provider-caption">
                  {t.lyricsSwitchedFrom.replace('{from}', () => lyrics.upgradedFrom ?? '')}
                </span>
              )}
            </span>
            <ChevronDown size={16} aria-hidden="true" />
          </>
        }
      />
      <button
        type="button"
        className="lyrics-tool"
        aria-label={t.lyricsSourcesManage}
        title={t.lyricsSourcesManage}
        onClick={onManage}
      >
        <Settings2 size={16} />
      </button>
    </div>
  );
}
