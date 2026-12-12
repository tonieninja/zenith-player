import type { StoredFlag } from '../../lyrics/flag';

export function FlagRow({
  flag,
  inverted = false,
  label,
  desc,
}: {
  flag: StoredFlag;
  inverted?: boolean;
  label: string;
  desc?: string;
}) {
  const value = flag.useValue();
  const on = inverted ? !value : value;
  return (
    <div className="plugin-setting-row">
      <div className="plugin-setting-label">
        <span>{label}</span>
        {desc && <span className="plugin-desc">{desc}</span>}
      </div>
      <button
        role="switch"
        aria-checked={on}
        aria-label={label}
        className={`plugin-toggle ${on ? 'on' : ''}`}
        onClick={() => flag.set(inverted ? on : !on)}
      >
        <span className="plugin-toggle-knob" />
      </button>
    </div>
  );
}
