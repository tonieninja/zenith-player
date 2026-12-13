import { useState } from 'react';
import type { Strings } from '../../i18n';
import {
  getOverlayAlign,
  getOverlayFontSize,
  getOverlayHideMeta,
  getOverlayOpacity,
  isHighContrastLyrics,
  setHighContrastLyrics,
  setOverlayAlign,
  setOverlayFontSize,
  setOverlayHideMeta,
  setOverlayOpacity,
  type OverlayFontSize,
} from '../../plugins/lyricsOverlay';
import { OptionRow, RangeRow, Switch } from '../ui/OptionRow';
import { Select } from '../ui/Select';
import { LinuxNote } from './LinuxNotes';

type Align = ReturnType<typeof getOverlayAlign>;

export function OverlayOptions({ t }: { t: Strings }) {
  const [contrast, setContrast] = useState(isHighContrastLyrics);
  const [font, setFont] = useState(getOverlayFontSize);
  const [align, setAlign] = useState(getOverlayAlign);
  const [opacity, setOpacity] = useState(getOverlayOpacity);
  const [hideMeta, setHideMeta] = useState(getOverlayHideMeta);
  return (
    <>
      <LinuxNote t={t} about="noPin" />
      <OptionRow label={t.highContrastLyrics} desc={t.highContrastLyricsDesc}>
        <Switch
          on={contrast}
          label={t.highContrastLyrics}
          onChange={() => {
            setContrast(!contrast);
            setHighContrastLyrics(!contrast);
          }}
        />
      </OptionRow>
      <OptionRow label={t.overlayFontSize} desc={t.overlayFontSizeDesc}>
        <Select<OverlayFontSize>
          value={font}
          ariaLabel={t.overlayFontSize}
          options={[
            { value: 'auto', label: t.overlaySizeAuto },
            { value: 'sm', label: t.overlaySizeSm },
            { value: 'md', label: t.overlaySizeMd },
            { value: 'lg', label: t.overlaySizeLg },
            { value: 'xl', label: t.overlaySizeXl },
          ]}
          onChange={(v) => {
            setFont(v);
            setOverlayFontSize(v);
          }}
        />
      </OptionRow>
      <OptionRow label={t.overlayPosition} desc={t.overlayPositionDesc}>
        <Select<Align>
          value={align}
          ariaLabel={t.overlayPosition}
          options={[
            { value: 'bottom', label: t.overlayPosBottom },
            { value: 'center', label: t.overlayPosCenter },
            { value: 'top', label: t.overlayPosTop },
          ]}
          onChange={(v) => {
            setAlign(v);
            setOverlayAlign(v);
          }}
        />
      </OptionRow>
      <RangeRow
        label={t.overlayOpacity}
        desc={t.overlayOpacityDesc}
        min={0.45}
        max={0.95}
        step={0.01}
        value={opacity}
        shown={`${Math.round(opacity * 100)}%`}
        onChange={(v) => {
          setOpacity(v);
          setOverlayOpacity(v);
        }}
      />
      <OptionRow label={t.overlayHideMeta} desc={t.overlayHideMetaDesc}>
        <Switch
          on={hideMeta}
          label={t.overlayHideMeta}
          onChange={() => {
            setHideMeta(!hideMeta);
            setOverlayHideMeta(!hideMeta);
          }}
        />
      </OptionRow>
    </>
  );
}
