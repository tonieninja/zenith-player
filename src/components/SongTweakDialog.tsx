import { useState } from 'react';
import { X } from 'lucide-react';
import type { Track } from '../api/youtube';
import {
  getSongTweak,
  parseClock,
  saveSongTweak,
  TWEAK_MAX_DB,
  type SongTweak,
} from '../audio/songTweaks';
import { translations, type Language } from '../i18n';
import { formatTime } from '../utils/playback';
import { ModalOverlay } from './ui/ModalOverlay';
import { RangeRow } from './ui/OptionRow';

const shown = (v?: number) => (v ? formatTime(v) : '');

/** Od której do której sekundy gra ten utwór i o ile głośniej albo ciszej. */
export function SongTweakDialog({
  lang,
  track,
  now,
  onClose,
}: {
  lang: Language;
  track: Track;
  /** Pozycja w utworze, gdy to on gra. */
  now?: () => number;
  onClose: () => void;
}) {
  const t = translations[lang];
  const [old] = useState(() => getSongTweak(track.id));
  const [from, setFrom] = useState(() => shown(old.from));
  const [to, setTo] = useState(() => shown(old.to));
  const [db, setDb] = useState(old.db ?? 0);
  const [start, end] = [parseClock(from), parseClock(to)];
  const valid =
    !Number.isNaN(start) && !Number.isNaN(end) && (end === null || end > (start ?? 0) + 1);
  const save = (next: SongTweak) => {
    saveSongTweak(track.id, next);
    onClose();
  };

  const time = (label: string, value: string, set: (v: string) => void, hint: string) => (
    <label className="np-field">
      <span className="np-field-label">{label}</span>
      <span className="song-tweak-time">
        <input
          className="settings-text-input np-input"
          type="text"
          inputMode="numeric"
          value={value}
          placeholder={hint}
          aria-invalid={!valid}
          onChange={(e) => set(e.target.value)}
        />
        {now && (
          <button type="button" className="np-cancel-btn" onClick={() => set(formatTime(now()))}>
            {t.tweakNow}
          </button>
        )}
      </span>
    </label>
  );

  return (
    <ModalOverlay onClick={onClose} onEscape={onClose} testId="song-tweak">
      <div className="glass-modal-container lib-dialog" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2 title={track.title}>{track.title}</h2>
          <button
            type="button"
            className="modal-close-icon"
            aria-label={t.winClose}
            title={t.winClose}
            onClick={onClose}
          >
            <X size={26} />
          </button>
        </div>
        <form
          className="modal-body lib-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (valid) save({ from: start ?? 0, to: end ?? 0, db });
          }}
        >
          {time(t.tweakFrom, from, setFrom, '0:00')}
          {time(t.tweakTo, to, setTo, shown(track.durationSec ?? 0))}
          <RangeRow
            stacked
            label={t.tweakVolume}
            min={-TWEAK_MAX_DB}
            max={TWEAK_MAX_DB}
            value={db}
            shown={`${db > 0 ? '+' : ''}${db} dB`}
            onChange={setDb}
          />
          <div className="np-actions">
            <button type="button" className="np-cancel-btn" onClick={() => save({})}>
              {t.tweakReset}
            </button>
            <button type="submit" className="np-create-btn" disabled={!valid}>
              {t.tweakSave}
            </button>
          </div>
        </form>
      </div>
    </ModalOverlay>
  );
}
