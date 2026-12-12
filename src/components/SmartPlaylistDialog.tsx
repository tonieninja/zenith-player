import { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { X } from 'lucide-react';
import type { Collection } from '../api/library';
import { errorText, translations, type Language } from '../i18n';
import {
  daysFor,
  DEFAULT_RULE,
  genreLabels,
  GENRES,
  LIMITS,
  periodLabel,
  pickLabel,
  ruleName,
  tempoLabel,
  TEMPOS,
  type SmartRule,
} from '../utils/smartRule';
import { pushToast } from './Toast';
import { ModalOverlay } from './ui/ModalOverlay';
import { Select, type SelectOption } from './ui/Select';

/** Nowa playlista z reguły albo zmiana istniejącej. */
export function SmartPlaylistDialog({
  lang,
  initial,
  onDone,
  onClose,
}: {
  lang: Language;
  initial?: Collection;
  onDone: (id: number) => void;
  onClose: () => void;
}) {
  const t = translations[lang];
  const [rule, setRule] = useState<SmartRule>(initial?.rule ?? DEFAULT_RULE);
  const auto = ruleName(rule, lang);
  // nazwa wzięta z reguły zmienia się razem z nią, a własna zostaje
  const [name, setName] = useState(() =>
    initial?.rule && initial.name !== ruleName(initial.rule, lang) ? initial.name : ''
  );
  const [folder, setFolder] = useState(initial?.folder ?? '');
  const set = (part: Partial<SmartRule>) => setRule((r) => ({ ...r, ...part }));
  const save = () =>
    void invoke<number>('lib_collection_save', {
      id: initial?.id ?? null,
      name: name.trim() || auto,
      folder,
      rule,
    })
      .then(onDone)
      .catch((e) => pushToast(errorText(t, e), 'error'));

  const field = <T extends string | number>(
    label: string,
    value: T,
    options: SelectOption<T>[],
    onChange: (v: T) => void
  ) => (
    <div className="np-field">
      <span className="np-field-label">{label}</span>
      <Select value={value} ariaLabel={label} options={options} onChange={onChange} />
    </div>
  );

  return (
    <ModalOverlay onClick={onClose} onEscape={onClose} testId="smart-dialog">
      <div
        className="glass-modal-container lib-dialog smart-dialog"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <h2>{initial ? t.smartEdit : t.smartNew}</h2>
          <button
            type="button"
            className="modal-close-icon"
            aria-label={t.winClose}
            onClick={onClose}
          >
            <X size={26} />
          </button>
        </div>
        <form
          className="modal-body lib-form smart-form"
          onSubmit={(e) => {
            e.preventDefault();
            save();
          }}
        >
          {field(
            t.smartPick,
            rule.pick,
            (['most', 'forgotten', 'added'] as const).map((value) => ({
              value,
              label: pickLabel(value, lang),
            })),
            (pick) => set({ pick, days: daysFor(pick).includes(rule.days) ? rule.days : 90 })
          )}
          {field(
            rule.pick === 'forgotten' ? t.smartUnheard : t.smartPeriod,
            rule.days,
            daysFor(rule.pick).map((value) => ({ value, label: periodLabel(value, lang) })),
            (days) => set({ days })
          )}
          {field(
            t.smartTempo,
            TEMPOS.findIndex(([from]) => from === rule.bpm?.[0]),
            [-1, ...TEMPOS.keys()].map((value) => ({
              value,
              label: value < 0 ? t.smartAny : tempoLabel(value, lang),
            })),
            (i) => set({ bpm: TEMPOS[i] ?? null })
          )}
          {field(
            t.smartGenre,
            rule.genre ?? '',
            ['', ...GENRES].map((value, i) => ({
              value,
              label: value ? genreLabels(lang)[i - 1] : t.smartAny,
            })),
            (genre) => set({ genre: genre || null })
          )}
          {field(
            t.smartLimit,
            rule.limit,
            LIMITS.map((value) => ({ value, label: String(value) })),
            (limit) => set({ limit })
          )}
          <label className="np-field">
            <span className="np-field-label">{t.libFolderOptional}</span>
            <input
              className="lib-input"
              value={folder}
              maxLength={120}
              onChange={(e) => setFolder(e.target.value)}
            />
          </label>
          <label className="np-field smart-wide">
            <span className="np-field-label">{t.smartName}</span>
            <input
              className="lib-input"
              placeholder={auto}
              value={name}
              maxLength={120}
              onChange={(e) => setName(e.target.value)}
            />
          </label>
          {(rule.bpm || rule.genre) && <p className="plugin-desc smart-wide">{t.smartCheckNote}</p>}
          <button type="submit" className="np-create-btn smart-wide">
            {t.libSave}
          </button>
        </form>
      </div>
    </ModalOverlay>
  );
}
