import { useState } from 'react';
import { translations, type Language } from '../../i18n';
import {
  EQ_BASS_MAX_DB,
  EQ_LABELS,
  EQ_MAX_DB,
  EQ_MIN_DB,
  EQ_PRESET_BASS,
  EQ_PRESETS,
  getEqBands,
  getEqBass,
  getEqPreset,
  setEqBands,
} from '../../plugins/equalizer';
import { OptionRow, RangeRow } from '../ui/OptionRow';
import { Select } from '../ui/Select';
import { HeadphoneProfile } from './HeadphoneProfile';

const signed = (db: number) => (db > 0 ? `+${db}` : String(db));

export function EqualizerOptions({ lang }: { lang: Language }) {
  const t = translations[lang];
  const names: Record<string, string | undefined> = t;
  const [bands, setBands] = useState(getEqBands);
  const [preset, setPreset] = useState(getEqPreset);
  const [bass, setBass] = useState(getEqBass);
  const apply = (nextBands: number[], nextPreset: string, nextBass: number) => {
    setBands(nextBands);
    setPreset(nextPreset);
    setBass(nextBass);
    setEqBands(nextBands, nextPreset, nextBass);
  };
  return (
    <>
      <OptionRow label={t.eqPreset}>
        <Select
          value={preset}
          ariaLabel={t.eqPreset}
          options={[
            ...Object.keys(EQ_PRESETS).map((k) => ({ value: k, label: names[`eqP_${k}`] ?? k })),
            ...(preset === 'custom' ? [{ value: 'custom', label: t.eqCustom }] : []),
          ]}
          onChange={(k) => {
            if (EQ_PRESETS[k]) apply([...EQ_PRESETS[k]], k, EQ_PRESET_BASS[k] ?? 0);
          }}
        />
      </OptionRow>
      <RangeRow
        label={t.eqBass}
        desc={t.eqBassDesc}
        min={0}
        max={EQ_BASS_MAX_DB}
        value={bass}
        shown={`${signed(bass)} dB`}
        onChange={(v) => apply(bands, 'custom', v)}
      />
      {/* pionowe suwaki obok siebie, żeby krzywą korektora było widać naraz */}
      <div className="eq-bands">
        {bands.map((g, i) => (
          <label className="eq-band" key={EQ_LABELS[i]}>
            <span className="eq-band-db">{signed(g)}</span>
            <span className="eq-band-slot">
              <input
                type="range"
                min={EQ_MIN_DB}
                max={EQ_MAX_DB}
                step={1}
                value={g}
                aria-label={`${EQ_LABELS[i]} Hz`}
                aria-valuetext={`${signed(g)} dB`}
                onChange={(e) =>
                  apply(
                    bands.map((b, j) => (j === i ? Number(e.target.value) : b)),
                    'custom',
                    bass
                  )
                }
              />
            </span>
            <span className="eq-band-hz">{EQ_LABELS[i]}</span>
          </label>
        ))}
      </div>
      <HeadphoneProfile lang={lang} />
    </>
  );
}
