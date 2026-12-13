import type { KeyboardEvent } from 'react';
import type { Strings } from '../../i18n';
import type { PanelTab } from '../../utils/uiSnapshot';

interface PlayerTabsProps {
  tabs: PanelTab[];
  active: PanelTab;
  t: Strings;
  /** Odcinek podcastu ma w miejscu tekstu swój opis. */
  episode: boolean;
  onPick: (tab: PanelTab) => void;
}

export function PlayerTabs({ tabs, active, t, episode, onPick }: PlayerTabsProps) {
  const label = {
    lyrics: episode ? t.npDesc : t.lyrics,
    upnext: t.upNext,
    related: t.relatedTab,
    comments: t.commentsTab,
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
    if (!step) return;
    // inaczej strzałka trafia też do globalnego przewijania utworu
    e.preventDefault();
    const to = (tabs.indexOf(active) + step + tabs.length) % tabs.length;
    onPick(tabs[to]);
    e.currentTarget.querySelectorAll<HTMLElement>('[role=tab]')[to].focus();
  };
  return (
    <div className="player-tabs" role="tablist" onKeyDown={onKeyDown}>
      {tabs.map((tab) => (
        <button
          key={tab}
          type="button"
          role="tab"
          data-tab={tab}
          className="player-tab"
          aria-selected={tab === active}
          tabIndex={tab === active ? 0 : -1}
          onClick={() => onPick(tab)}
        >
          {label[tab]}
        </button>
      ))}
    </div>
  );
}
