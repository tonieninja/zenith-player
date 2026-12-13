import { invoke } from '@tauri-apps/api/core';
import { useEffect, useId, useRef, useState, useSyncExternalStore } from 'react';
import type { Strings } from '../i18n';
import {
  defaultColor,
  onSource,
  readAppIcon,
  readColor,
  readFont,
  readGlass,
  readSkin,
  readSource,
  readTheme,
  setAppIcon,
  setColor,
  setFont,
  setGlass,
  setSkin,
  setSource,
  setTheme,
  type ColorKind,
  type ColorSource,
  type Skin,
  type Theme,
} from '../utils/appearance';
import { PALETTES, paletteOf, type PaletteId } from '../utils/palettes';
import { setZoom, useZoom, ZOOMS } from '../utils/zoom';
import { pushToast } from './Toast';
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

export function SkinSelect({ t }: { t: Strings }) {
  const [skin, setLocal] = useState(readSkin);
  return (
    <Select<Skin>
      value={skin}
      options={[
        { value: 'zenith', label: 'Zenith' },
        { value: 'coral', label: 'Coral' },
        { value: 'fjord', label: 'Fjord' },
        { value: 'pixel', label: 'Pixel' },
        { value: 'contrast', label: t.skinContrast },
      ]}
      ariaLabel={t.skin}
      onChange={(next) => {
        setLocal(next);
        setSkin(next);
      }}
    />
  );
}

// domyślny kolor zależy od stylu i motywu, a motyw może zmienić sam system przy otwartych ustawieniach
const themeChanges = (notify: () => void) => {
  const seen = new MutationObserver(notify);
  seen.observe(document.documentElement, { attributeFilter: ['data-theme', 'data-skin'] });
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
  const tiles: [ColorSource, string][] = [
    ['own', t.colorSourceOwn],
    ['cover', t.colorSourceCover],
    ['system', t.colorSourceSystem],
    ...(Object.keys(PALETTES) as PaletteId[]).map((id): [PaletteId, string] => [
      id,
      PALETTES[id].name,
    ]),
  ];
  return (
    <>
      <div className="settings-row-item settings-toggle-row">
        <div className="settings-account-info">
          <span className="setting-label">{t.colorSource}</span>
          <span className="plugin-desc">{t.colorSourceDesc}</span>
        </div>
      </div>
      <div className="palette-grid" role="group" aria-label={t.colorSource}>
        {tiles.map(([id, name]) => {
          const palette = paletteOf(id);
          return (
            <button
              key={id}
              type="button"
              className="palette-tile"
              aria-pressed={source === id}
              onClick={() => setSource(id)}
            >
              {palette && (
                <span
                  className="palette-swatch"
                  aria-hidden
                  style={{
                    background: `linear-gradient(100deg, ${palette.tint} 34%, ${palette.primary} 34% 67%, ${palette.accent} 67%)`,
                  }}
                />
              )}
              {name}
            </button>
          );
        })}
      </div>
      {!paletteOf(source) && (
        <ColorRow t={t} kind="primary" name={t.colorPrimary} desc={t.colorPrimaryDesc} />
      )}
      {(source === 'own' || source === 'cover') && (
        <ColorRow t={t} kind="secondary" name={t.colorSecondary} desc={t.colorSecondaryDesc} />
      )}
    </>
  );
}

export function GlassSelect({ t }: { t: Strings }) {
  const [glass, setLocal] = useState(readGlass);
  const [works, setWorks] = useState(true);
  useEffect(() => {
    void invoke<boolean>('glass_supported').then(setWorks, () => undefined);
  }, []);
  if (!works)
    return (
      <span className="plugin-desc">
        {t.settingOnlyOn.replace('{systems}', () => 'Windows 11 22H2')}
      </span>
    );
  return (
    <Select
      value={glass}
      options={[
        { value: 'off', label: t.glassOff },
        { value: 'mica', label: 'Mica' },
        { value: 'acrylic', label: 'Acrylic' },
      ]}
      ariaLabel={t.glass}
      onChange={(next) => {
        setLocal(next);
        void setGlass(next);
      }}
    />
  );
}

export function ZoomSelect({ t }: { t: Strings }) {
  return (
    <Select
      value={useZoom()}
      options={ZOOMS.map((z) => ({ value: z, label: `${Math.round(z * 100)}%` }))}
      ariaLabel={t.zoom}
      onChange={setZoom}
    />
  );
}

/** Brakująca czcionka ma szerokość tej zapasowej, obojętnie której. */
function fontMissing(name: string): boolean {
  const ctx = document.createElement('canvas').getContext('2d');
  if (!ctx || !name) return false;
  const width = (font: string) => {
    ctx.font = `72px ${font}`;
    return ctx.measureText('mmmwwwiiillł0Ω').width;
  };
  return ['monospace', 'serif'].every((spare) => width(`"${name}", ${spare}`) === width(spare));
}

export function FontSetting({ t }: { t: Strings }) {
  const [font, setLocal] = useState(readFont);
  const [known, setKnown] = useState<string[]>([]);
  const list = useId();
  useEffect(() => {
    void invoke<string[]>('system_fonts').then(setKnown, () => undefined);
  }, []);
  const change = (next: string) => {
    setLocal(next);
    setFont(next);
  };
  return (
    <div className="font-control">
      <input
        type="text"
        className="settings-text-input"
        list={list}
        value={font}
        maxLength={80}
        spellCheck={false}
        placeholder={t.fontDefault}
        aria-label={t.font}
        onChange={(e) => change(e.target.value)}
      />
      <datalist id={list}>
        {known.map((name) => (
          <option key={name} value={name} />
        ))}
      </datalist>
      <span className="plugin-desc" role="status">
        {fontMissing(readFont()) && t.fontMissing}
      </span>
    </div>
  );
}

const ICON_PX = 128;

/** Obraz mieści się w kwadracie cały, a puste boki zostają przezroczyste. */
async function iconFrom(file: File): Promise<string> {
  const img = await createImageBitmap(file);
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = ICON_PX;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('no canvas');
  const scale = ICON_PX / Math.max(img.width, img.height);
  const [w, h] = [img.width * scale, img.height * scale];
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(img, (ICON_PX - w) / 2, (ICON_PX - h) / 2, w, h);
  img.close();
  return canvas.toDataURL('image/png');
}

export function AppIconSetting({ t }: { t: Strings }) {
  const [icon, setLocal] = useState(readAppIcon);
  const picker = useRef<HTMLInputElement>(null);
  const change = (next: string | null) => {
    setLocal(next);
    setAppIcon(next);
  };
  return (
    <div className="app-icon-control">
      {icon && <img src={icon} alt="" />}
      {icon && (
        <button type="button" className="settings-action-btn" onClick={() => change(null)}>
          {t.appIconReset}
        </button>
      )}
      <button type="button" className="settings-action-btn" onClick={() => picker.current?.click()}>
        {t.appIconPick}
      </button>
      <input
        ref={picker}
        type="file"
        accept="image/*"
        hidden
        aria-label={t.appIcon}
        onChange={(e) => {
          const file = e.target.files?.[0];
          // ten sam plik wybrany drugi raz też ma zadziałać
          e.target.value = '';
          if (file) void iconFrom(file).then(change, () => pushToast(t.appIconBad, 'error'));
        }}
      />
    </div>
  );
}
