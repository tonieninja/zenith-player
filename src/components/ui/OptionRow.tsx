import type { ReactNode } from 'react';

/** Wiersz z opisem po lewej i kontrolką po prawej; pod wierszem w ustawieniach i w kartach funkcji. */
export function OptionRow({
  label,
  desc,
  stacked,
  children,
}: {
  label: ReactNode;
  desc?: ReactNode;
  stacked?: boolean;
  children?: ReactNode;
}) {
  return (
    <div className={`plugin-setting-row${stacked ? ' plugin-setting-row--stacked' : ''}`}>
      <div className="plugin-setting-label">
        <span>{label}</span>
        {desc && <span className="plugin-desc">{desc}</span>}
      </div>
      {children}
    </div>
  );
}

export function Switch({
  on,
  label,
  disabled,
  onChange,
}: {
  on: boolean;
  label: string;
  disabled?: boolean;
  onChange: () => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      disabled={disabled}
      className={`plugin-toggle${on ? ' on' : ''}`}
      onClick={onChange}
    >
      <span className="plugin-toggle-knob" />
    </button>
  );
}

export function RangeRow({
  label,
  desc,
  stacked,
  value,
  min,
  max,
  step = 1,
  shown,
  onChange,
}: {
  label: string;
  desc?: string;
  stacked?: boolean;
  value: number;
  min: number;
  max: number;
  step?: number;
  /** Wartość z jednostką obok suwaka, czytana też przez czytnik ekranu. */
  shown: string;
  onChange: (v: number) => void;
}) {
  return (
    <OptionRow label={label} desc={desc} stacked={stacked}>
      <div className="crossfade-secs-control">
        <input
          type="range"
          min={min}
          max={max}
          step={step}
          value={value}
          aria-label={label}
          aria-valuetext={shown}
          onChange={(e) => onChange(Number(e.target.value))}
        />
        <span className="crossfade-secs-value">{shown}</span>
      </div>
    </OptionRow>
  );
}
