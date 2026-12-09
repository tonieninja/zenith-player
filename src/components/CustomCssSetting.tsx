import { useState, useSyncExternalStore } from 'react';
import { translations, type Language } from '../i18n';
import {
  CUSTOM_CSS_MAX,
  customCssOn,
  customCssText,
  setCustomCss,
  setCustomCssOn,
  subscribeCustomCss,
} from '../utils/customCss';
import { Toggle } from './AutostartSetting';

export function CustomCssSetting({ lang }: { lang: Language }) {
  const t = translations[lang];
  const on = useSyncExternalStore(subscribeCustomCss, customCssOn);
  const [css, setCss] = useState(customCssText);
  return (
    <>
      <Toggle
        label={t.customCss}
        desc={t.customCssDesc}
        on={on}
        onChange={() => setCustomCssOn(!on)}
      />
      {on && (
        <div className="settings-row-item">
          <textarea
            className="settings-text-input custom-css-input"
            value={css}
            maxLength={CUSTOM_CSS_MAX}
            spellCheck={false}
            aria-label={t.customCss}
            placeholder=".player-bar { border-radius: 0; }"
            onChange={(e) => {
              setCss(e.target.value);
              setCustomCss(e.target.value);
            }}
          />
        </div>
      )}
    </>
  );
}
