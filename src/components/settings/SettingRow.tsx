import { useId, useState, type ReactNode } from 'react';
import { ChevronDown } from 'lucide-react';
import type { Strings } from '../../i18n';

export type SettingRowProps = {
  t: Strings;
  name: string;
  desc?: ReactNode;
  /** Etykieta rodzaju przy nazwie, np. „Dźwięk” przy wtyczce. */
  tag?: string;
  leading?: ReactNode;
  /** Przełącznik, lista albo przyciski po prawej. */
  children?: ReactNode;
  /** Treść pod wierszem; montuje się dopiero po rozwinięciu. */
  options?: () => ReactNode;
  defaultOpen?: boolean;
  /** Przejście na true rozwija wiersz, np. po włączeniu funkcji, którą trzeba jeszcze ustawić. */
  openWhen?: boolean;
};

export function SettingRow({
  t,
  name,
  desc,
  tag,
  leading,
  children,
  options,
  defaultOpen = false,
  openWhen = false,
}: SettingRowProps) {
  const id = useId();
  const [open, setOpen] = useState(defaultOpen);
  const [wasWanted, setWasWanted] = useState(openWhen);
  if (openWhen !== wasWanted) {
    setWasWanted(openWhen);
    if (openWhen) setOpen(true);
  }
  const toggle = () => setOpen((o) => !o);
  return (
    <>
      <div className="setting-row">
        {leading}
        <div
          className={`setting-text${options ? ' can-open' : ''}`}
          onClick={options ? toggle : undefined}
        >
          <span className="setting-label">
            {name}
            {tag && <span className="setting-tag">{tag}</span>}
          </span>
          {desc && <span className="plugin-desc">{desc}</span>}
        </div>
        <div className="setting-control">
          {options && (
            <button
              type="button"
              className="setting-expand"
              aria-expanded={open}
              aria-controls={id}
              aria-label={`${t.settingOptions}: ${name}`}
              title={t.settingOptions}
              onClick={toggle}
            >
              <ChevronDown size={18} className={`plugin-card-chevron${open ? ' open' : ''}`} />
            </button>
          )}
          {children}
        </div>
      </div>
      {options && open && (
        <div className="setting-options" id={id}>
          {options()}
        </div>
      )}
    </>
  );
}
