import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { SlidersVertical } from 'lucide-react';
import { isNativeAudio } from '../../audio/engine';
import type { Strings } from '../../i18n';
import {
  abLoopPhase,
  cycleAbLoop,
  getAbLoop,
  subscribeAbLoop,
  type AbLoopPhase,
} from '../../plugins/abLoop';
import {
  EFFECT_PRESETS,
  PLAYBACK_PITCHES,
  PLAYBACK_REVERBS,
  PLAYBACK_SPEEDS,
  presetOf,
  setEffects,
  useEffects,
} from '../../plugins/playbackSpeed';
import { OptionRow, RangeRow } from '../ui/OptionRow';

const signed = (n: number) => (n > 0 ? `+${n}` : n < 0 ? `−${-n}` : '0');

/** Tempo, tonacja, pogłos i pętla A-B w okienku nad paskiem odtwarzacza. */
export function EffectsButton({
  t,
  canLoop,
  getTime,
  onEqualizer,
}: {
  t: Strings;
  canLoop: boolean;
  getTime: () => number;
  onEqualizer: () => void;
}) {
  const effects = useEffects();
  const [phase, setPhase] = useState<AbLoopPhase>(() => abLoopPhase(getAbLoop()));
  useEffect(() => subscribeAbLoop((s) => setPhase(abLoopPhase(s))), []);
  const [open, setOpen] = useState(false);
  const [at, setAt] = useState({ right: 0, bottom: 0 });
  const trigger = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    if (!open) return;
    const place = () => {
      const r = trigger.current?.getBoundingClientRect();
      if (!r) return;
      const bar = trigger.current?.closest('.player-bar');
      const widest = window.innerWidth - (panel.current?.offsetWidth ?? 0) - 12;
      setAt({
        right: Math.max(12, Math.min(window.innerWidth - r.right - 120, widest)),
        bottom: window.innerHeight - (bar?.getBoundingClientRect().top ?? r.top) + 10,
      });
    };
    place();
    panel.current?.querySelector('button')?.focus();
    const onDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (panel.current?.contains(target) || trigger.current?.contains(target)) return;
      setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      e.stopPropagation();
      setOpen(false);
      trigger.current?.focus();
    };
    window.addEventListener('resize', place);
    window.addEventListener('mousedown', onDown, true);
    window.addEventListener('keydown', onKey, true);
    return () => {
      window.removeEventListener('resize', place);
      window.removeEventListener('mousedown', onDown, true);
      window.removeEventListener('keydown', onKey, true);
    };
  }, [open]);

  const preset = presetOf(effects);
  const active = preset !== 'normal' || phase !== 'off';
  const presets = [
    ['normal', t.presetNormal],
    ['slowed', t.presetSlowed],
    ['nightcore', t.presetNightcore],
  ] as const;
  // suwak chodzi po stopniach, bo odstępy między nimi nie są równe
  const steps = (
    label: string,
    values: readonly number[],
    value: number,
    shown: string,
    pick: (v: number) => void
  ) => (
    <RangeRow
      label={label}
      min={0}
      max={values.length - 1}
      value={values.indexOf(value)}
      shown={shown}
      onChange={(i) => pick(values[i])}
    />
  );
  const loopHint = { off: t.abLoopSetA, a: t.abLoopSetB, ab: t.abLoopClear }[phase];

  return (
    <>
      <button
        ref={trigger}
        type="button"
        className={`extra-icon-btn effects-btn${active ? ' active' : ''}`}
        aria-label={t.effects}
        title={t.effects}
        aria-haspopup="dialog"
        aria-expanded={open}
        data-testid="effects-btn"
        onClick={() => setOpen((o) => !o)}
      >
        <SlidersVertical size={20} />
      </button>
      {open &&
        createPortal(
          <div
            ref={panel}
            className="effects-panel"
            role="dialog"
            aria-label={t.effects}
            style={at}
          >
            {isNativeAudio() && (
              <div className="effects-presets" role="group" aria-label={t.effectPreset}>
                {presets.map(([id, label]) => (
                  <button
                    key={id}
                    type="button"
                    className={`effects-preset${preset === id ? ' active' : ''}`}
                    aria-pressed={preset === id}
                    onClick={() => setEffects(EFFECT_PRESETS[id])}
                  >
                    {label}
                  </button>
                ))}
              </div>
            )}
            {steps(t.playbackSpeed, PLAYBACK_SPEEDS, effects.speed, `${effects.speed}×`, (speed) =>
              setEffects({ speed })
            )}
            {isNativeAudio() && (
              <>
                {steps(
                  t.playbackPitch,
                  PLAYBACK_PITCHES,
                  effects.pitch,
                  signed(effects.pitch),
                  (pitch) => setEffects({ pitch })
                )}
                {steps(
                  t.reverb,
                  PLAYBACK_REVERBS,
                  effects.reverb,
                  [t.reverbOff, t.reverbLight, t.reverbMedium, t.reverbStrong][
                    PLAYBACK_REVERBS.indexOf(effects.reverb)
                  ],
                  (reverb) => setEffects({ reverb })
                )}
              </>
            )}
            <OptionRow label={t.abLoop} desc={loopHint}>
              <button
                type="button"
                className={`extra-icon-btn ab-loop-btn${{ off: '', a: ' armed', ab: ' active' }[phase]}`}
                data-phase={phase}
                data-testid="ab-loop-btn"
                aria-label={`${t.abLoop}: ${loopHint}`}
                aria-pressed={phase === 'ab'}
                disabled={!canLoop}
                onClick={() => cycleAbLoop(getTime())}
              >
                <span className="ab-loop-letter">A</span>
                <span className="ab-loop-dash" aria-hidden />
                <span className="ab-loop-letter">B</span>
              </button>
            </OptionRow>
            <OptionRow label={t.pluginName_equalizer}>
              <button
                type="button"
                className="np-cancel-btn"
                data-testid="effects-equalizer"
                onClick={() => {
                  setOpen(false);
                  onEqualizer();
                }}
              >
                {t.openAction}
              </button>
            </OptionRow>
          </div>,
          document.body
        )}
    </>
  );
}
