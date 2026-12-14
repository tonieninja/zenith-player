import type { StoredFlag } from '../../lyrics/flag';
import { OptionRow, Switch } from './OptionRow';

export function FlagRow({
  flag,
  inverted = false,
  label,
  desc,
  onChanged,
}: {
  flag: StoredFlag;
  inverted?: boolean;
  label: string;
  desc?: string;
  onChanged?: () => void;
}) {
  const value = flag.useValue();
  const on = inverted ? !value : value;
  return (
    <OptionRow label={label} desc={desc}>
      <Switch
        on={on}
        label={label}
        onChange={() => {
          flag.set(inverted ? on : !on);
          onChanged?.();
        }}
      />
    </OptionRow>
  );
}
