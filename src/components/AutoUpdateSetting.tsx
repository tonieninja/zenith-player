import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { translations, type Language } from '../i18n';
import { getAutoInstall, setAutoInstall } from '../utils/appUpdate';
import { Toggle } from './AutostartSetting';

export function AutoUpdateSetting({ lang }: { lang: Language }) {
  const t = translations[lang];
  const [supported, setSupported] = useState(false);
  const [on, setOn] = useState(getAutoInstall);
  useEffect(() => {
    void invoke<boolean>('auto_update_supported')
      .then(setSupported)
      .catch(() => undefined);
  }, []);
  if (!supported) return null;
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
