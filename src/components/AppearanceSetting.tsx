import { useState, useSyncExternalStore } from 'react';
import type { Strings } from '../i18n';
import {
  defaultColor,
  onSource,
  readColor,
  readSource,
  readTheme,
  setColor,
  setSource,
  setTheme,
  type ColorKind,
  type Theme,
} from '../utils/appearance';
import { Select } from './ui/Select';

export function ThemeSelect({ t }: { t: Strings }) {
  const [theme, setLocal] = useState(readTheme);
  const options: { value: Theme; label: string }[] = [
    { value: 'dark', label: t.themeDark },
    { value: 'light', label: t.themeLight },
    { value: 'system', label: t.themeSystem },
  ];
  return (
    <Select
      value={theme}
      options={options}
      ariaLabel={t.theme}
      onChange={(next) => {
        setLocal(next);
        setTheme(next);
      }}
    />
  );
}

// domyślny kolor zależy od motywu, a motyw może zmienić sam system przy otwartych ustawieniach
const themeChanges = (notify: () => void) => {
  const seen = new MutationObserver(notify);
  seen.observe(document.documentElement, { attributeFilter: ['data-theme'] });
  return () => seen.disconnect();
};

function ColorRow({
  t,
  kind,
  name,
  desc,
}: {
  t: Strings;
  kind: ColorKind;
  name: string;
  desc: string;
}) {
  const [color, setLocal] = useState(() => readColor(kind));
  useSyncExternalStore(themeChanges, () => document.documentElement.dataset.theme);
  const change = (hex: string | null) => {
    setLocal(hex);
    setColor(kind, hex);
  };
  return (
    <div className="settings-row-item settings-toggle-row">
      <div className="settings-account-info">
        <span className="setting-label">{name}</span>
        <span className="plugin-desc">{desc}</span>
      </div>
      <div className="color-control">
        {color && (
          <button type="button" className="settings-action-btn" onClick={() => change(null)}>
            {t.colorDefault}
          </button>
        )}
        <input
          type="color"
          className="color-input"
          aria-label={name}
          value={color ?? defaultColor(kind)}
          onChange={(e) => change(e.target.value)}
        />
      </div>
    </div>
  );
}

export function ColorOptions({ t }: { t: Strings }) {
  const source = useSyncExternalStore(onSource, readSource);
  return (
    <>
      <div className="settings-row-item settings-toggle-row">
        <div className="settings-account-info">
          <span className="setting-label">{t.colorSource}</span>
          <span className="plugin-desc">{t.colorSourceDesc}</span>
        </div>
        <Select
          value={source}
          options={[
            { value: 'own', label: t.colorSourceOwn },
            { value: 'cover', label: t.colorSourceCover },
            { value: 'system', label: t.colorSourceSystem },
          ]}
          ariaLabel={t.colorSource}
          onChange={setSource}
        />
      </div>
      <ColorRow t={t} kind="primary" name={t.colorPrimary} desc={t.colorPrimaryDesc} />
      {source !== 'system' && (
        <ColorRow t={t} kind="secondary" name={t.colorSecondary} desc={t.colorSecondaryDesc} />
      )}
    </>
  );
}
