import { act, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it } from 'vitest';
import { PlayerTabs } from '../components/player/PlayerTabs';
import { translations } from '../i18n';
import type { PanelTab } from '../utils/uiSnapshot';

const TABS: PanelTab[] = ['lyrics', 'upnext', 'related', 'comments'];

function Host() {
  const [tab, setTab] = useState<PanelTab>('lyrics');
  return (
    <PlayerTabs tabs={TABS} active={tab} t={translations.en} episode={false} onPick={setTab} />
  );
}

it('walks the tabs with the arrow keys and keeps the song where it was', () => {
  const el = document.body.appendChild(document.createElement('div'));
  act(() => createRoot(el).render(<Host />));
  const selected = () => el.querySelector('[aria-selected=true]')!;
  const press = (key: string) => {
    const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true });
    act(() => void selected().dispatchEvent(e));
    return e.defaultPrevented;
  };
  expect(press('ArrowLeft')).toBe(true);
  expect(selected().getAttribute('data-tab')).toBe('comments');
  expect(document.activeElement).toBe(selected());
  press('ArrowRight');
  expect(selected().getAttribute('data-tab')).toBe('lyrics');
  expect(el.querySelectorAll('[tabindex="0"]')).toHaveLength(1);
  expect(press('ArrowUp')).toBe(false);
});
