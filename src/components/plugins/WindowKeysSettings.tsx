import { useState } from 'react';
import { Plus, X } from 'lucide-react';
import type { Strings } from '../../i18n';
import {
  addKey,
  comboOf,
  isReserved,
  KEY_ACTIONS,
  type KeyAction,
  PLAYBACK_ACTIONS,
  prettyKey,
  removeKey,
  resetKeyBindings,
  useKeyBindings,
  WINDOW_ACTIONS,
} from '../../plugins/keyboardShortcuts';
import { pushToast } from '../Toast';
import './WindowKeysSettings.css';

/** Wszystkie skróty w oknie: lista do czytania i edytor naraz, w ustawieniach i pod „?”. */
export function WindowKeysSettings({ t }: { t: Strings }) {
  const bindings = useKeyBindings();
  const [listening, setListening] = useState<KeyAction | null>(null);
  const name = (a: KeyAction) => t[KEY_ACTIONS[a].label];

  const row = (a: KeyAction) => (
    <li key={a} className="key-row" data-testid={`key-${a}`}>
      <span className="key-row-name">{name(a)}</span>
      <span className="key-row-keys">
        {bindings[a].map((combo) => (
          <button
            key={combo}
            type="button"
            className="key-chip"
            aria-label={`${t.hkClear}: ${name(a)}, ${prettyKey(combo)}`}
            title={t.hkClear}
            onClick={() => removeKey(a, combo)}
          >
            <kbd>{prettyKey(combo)}</kbd>
            <X size={12} aria-hidden />
          </button>
        ))}
        <button
          type="button"
          className={`key-add hotkey-capture${listening === a ? ' listening' : ''}`}
          aria-label={listening === a ? t.hkPress : `${t.hkAdd}: ${name(a)}`}
          title={t.hkAdd}
          onClick={() => setListening(a)}
          onBlur={() => setListening((l) => (l === a ? null : l))}
          onKeyDown={(e) => {
            if (listening !== a || e.key === 'Tab') return;
            e.preventDefault();
            e.stopPropagation();
            if (e.key === 'Escape') return setListening(null);
            const combo = comboOf(e);
            if (!combo || isReserved(combo)) return;
            setListening(null);
            const from = addKey(a, combo);
            if (!from) return;
            const what = t.hkMoved.replace('{key}', () => prettyKey(combo));
            pushToast(
              what.replace('{name}', () => name(from)),
              'info'
            );
          }}
        >
          {listening === a ? t.hkPress : <Plus size={14} aria-hidden />}
        </button>
      </span>
    </li>
  );
  const fixed = (keys: string, what: string) => (
    <li className="key-row">
      <span className="key-row-name">{what}</span>
      <kbd>{prettyKey(keys)}</kbd>
    </li>
  );

  return (
    <div className="plugin-setting-col" data-testid="window-keys">
      <p className="plugin-desc">{t.hkWindowHint}</p>
      <h4 className="key-group">{t.settingsCat_playback}</h4>
      <ul className="key-list">{PLAYBACK_ACTIONS.map(row)}</ul>
      <h4 className="key-group">{t.hkWindow}</h4>
      <ul className="key-list">
        {WINDOW_ACTIONS.map(row)}
        {fixed('Esc', t.hkEscape)}
        {fixed('Ctrl+A', t.hkSelectAll)}
      </ul>
      <div>
        <button type="button" className="np-cancel-btn" onClick={resetKeyBindings}>
          {t.hkReset}
        </button>
      </div>
    </div>
  );
}
