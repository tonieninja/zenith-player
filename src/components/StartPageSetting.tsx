import { useState } from 'react';
import { translations, type Language } from '../i18n';
import { Select } from './ui/Select';

const KEY = 'zenith_start_page';
const PAGES = ['auto', 'home', 'explore', 'library'] as const;
export type StartPage = (typeof PAGES)[number];

export function readStartPage(): StartPage {
  const v = localStorage.getItem(KEY);
  return PAGES.find((p) => p === v) ?? 'auto';
}

export const saveStartPage = (p: StartPage) => localStorage.setItem(KEY, p);

export function StartPageSetting({ lang }: { lang: Language }) {
  const t = translations[lang];
  const [value, setValue] = useState(readStartPage);
  const label: Record<StartPage, string> = {
    auto: t.startPageAuto,
    home: t.home,
    explore: t.explore,
    library: t.library,
  };
  return (
    <div className="settings-row-item settings-toggle-row">
      <div className="settings-account-info">
        <span className="setting-label">{t.startPage}</span>
        <span className="plugin-desc">{t.startPageDesc}</span>
      </div>
      <Select
        value={value}
        options={PAGES.map((p) => ({ value: p, label: label[p] }))}
        onChange={(p: StartPage) => {
          setValue(p);
          saveStartPage(p);
        }}
        ariaLabel={t.startPage}
      />
    </div>
  );
}
