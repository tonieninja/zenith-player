import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { translations, type Language } from '../i18n';
import { Select } from './ui/Select';

const KEY = 'zenith_region';

function saveRegion(code: string): Promise<unknown> {
  if (code) localStorage.setItem(KEY, code);
  else localStorage.removeItem(KEY);
  return invoke('set_content_region', { code });
}

export const resetRegion = () => saveRegion('').catch(() => undefined);

/** Kraj list przebojów i poleceń, osobno od języka; bez wyboru obowiązuje kraj z ustawień systemu. */
export function RegionSetting({ lang, onChanged }: { lang: Language; onChanged: () => void }) {
  const t = translations[lang];
  const [regions, setRegions] = useState<string[]>([]);
  const [code, setCode] = useState(() => localStorage.getItem(KEY) ?? '');
  useEffect(() => {
    invoke<string[]>('content_regions').then(setRegions, () => undefined);
  }, []);
  const names = new Intl.DisplayNames(lang, { type: 'region' });
  const nameOf = (c: string) => names.of(c) ?? c;
  return (
    <div className="settings-row-item settings-toggle-row">
      <div className="settings-account-info">
        <span className="setting-label">{t.region}</span>
        <span className="plugin-desc">{t.regionDesc}</span>
      </div>
      <Select
        value={code}
        ariaLabel={t.region}
        options={[
          { value: '', label: t.regionAuto },
          ...regions
            .map((c) => ({ value: c, label: nameOf(c) }))
            .sort((a, b) => a.label.localeCompare(b.label, lang)),
        ]}
        onChange={(next) => {
          setCode(next);
          void saveRegion(next).then(onChanged, () => undefined);
        }}
      />
    </div>
  );
}
