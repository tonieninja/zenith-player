import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { translations, type Language } from '../i18n';
import { getAutoInstall, setAutoInstall } from '../utils/appUpdate';
import { Toggle } from './AutostartSetting';
import { SettingRow } from './settings/SettingRow';

export function AutoUpdateSetting({ lang }: { lang: Language }) {
  const t = translations[lang];
  const [supported, setSupported] = useState<boolean | null>(null);
  const [on, setOn] = useState(getAutoInstall);
  useEffect(() => {
    void invoke<boolean>('auto_update_supported')
      .then(setSupported)
      .catch(() => undefined);
  }, []);
  if (supported === null) return null;
  if (!supported)
    return (
      <div className="setting-entry is-unavailable">
        <SettingRow t={t} name={t.autoUpdateTitle} desc={t.autoUpdateNotHere} />
      </div>
    );
  return (
    <Toggle
      label={t.autoUpdateTitle}
      desc={t.autoUpdateDesc}
      on={on}
      onChange={() => {
        setAutoInstall(!on);
        setOn(!on);
      }}
    />
  );
}
