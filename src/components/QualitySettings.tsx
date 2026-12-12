import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { getQuality, QUALITIES, setQuality, type Quality, type QualityUse } from '../audio/quality';
import { translations, type Language } from '../i18n';
import { Select } from './ui/Select';

/** Ile danych idzie na dźwięk: zwykle, w sieci taryfowej i przy pobieraniu. */
export function QualitySettings({ lang }: { lang: Language }) {
  const t = translations[lang];
  const [metered, setMetered] = useState<boolean | null>(null);
  useEffect(() => {
    void invoke<boolean | null>('network_metered').then(setMetered, () => undefined);
  }, []);
  const names: Record<Quality, string> = {
    auto: t.regionAuto,
    low: t.qualityLow,
    normal: t.qualityNormal,
    high: t.qualityHigh,
  };
  const options = QUALITIES.map((value) => ({ value, label: names[value] }));
  return (
    <>
      <Row use="stream" label={t.audioQuality} desc={t.audioQualityDesc} options={options} />
      {metered !== null && (
        <Row
          use="metered"
          label={t.audioQualityMetered}
          desc={`${t.audioQualityMeteredDesc}${metered ? ` ${t.audioQualityMeteredNow}` : ''}`}
          options={options}
        />
      )}
      <Row use="file" label={t.audioQualityFile} desc={t.audioQualityFileDesc} options={options} />
    </>
  );
}

function Row({
  use,
  label,
  desc,
  options,
}: {
  use: QualityUse;
  label: string;
  desc: string;
  options: { value: Quality; label: string }[];
}) {
  const [value, setValue] = useState(() => getQuality(use));
  return (
    <div className="settings-row-item settings-toggle-row">
      <div className="settings-account-info">
        <span className="setting-label">{label}</span>
        <span className="plugin-desc">{desc}</span>
      </div>
      <Select
        value={value}
        options={options}
        onChange={(v) => {
          setValue(v);
          setQuality(use, v);
        }}
        ariaLabel={label}
      />
    </div>
  );
}
