import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { X } from 'lucide-react';
import { setTrackTags, useOwnShelf } from '../../api/library';
import type { Track } from '../../api/youtube';
import { errorText, translations, type Language } from '../../i18n';
import { pushToast } from '../Toast';
import { ModalOverlay } from '../ui/ModalOverlay';

export function TagsDialog({
  lang,
  track,
  onClose,
}: {
  lang: Language;
  track: Track;
  onClose: () => void;
}) {
  const t = translations[lang];
  const [tags, setTags] = useState<string[]>([]);
  // zapis kasuje stare tagi i wstawia listę z okna, więc bez udanego odczytu skasowałby wszystkie
  const [loaded, setLoaded] = useState<'loading' | 'ok' | 'failed'>('loading');
  const known = useOwnShelf().tags.map((x) => x.tag);
  const [text, setText] = useState('');
  useEffect(() => {
    void invoke<string[]>('lib_track_tags', { videoId: track.id }).then(
      (saved) => {
        setTags((typed) => [...new Set([...saved, ...typed])]);
        setLoaded('ok');
      },
      (e) => {
        setLoaded('failed');
        pushToast(errorText(t, e), 'error');
      }
    );
  }, [track.id, t]);
  const add = (raw: string) => {
    const v = raw.trim().toLowerCase();
    if (v && !tags.includes(v)) setTags([...tags, v]);
    setText('');
  };
  const save = () =>
    loaded === 'ok' &&
    void setTrackTags(track, text.trim() ? [...tags, text] : tags)
      .then(() => {
        pushToast(t.libTagsSaved, 'success');
        onClose();
      })
      .catch((e) => pushToast(errorText(t, e), 'error'));
  return (
    <ModalOverlay onClick={onClose} onEscape={onClose} testId="tags-dialog">
      <div className="glass-modal-container lib-dialog" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2 title={track.title}>{t.libTagsFor.replace('{title}', () => track.title)}</h2>
          <button
            type="button"
            className="modal-close-icon"
            aria-label={t.winClose}
            onClick={onClose}
          >
            <X size={26} />
          </button>
        </div>
        <div className="modal-body lib-form">
          <div className="lib-chips">
            {tags.map((g) => (
              <button
                key={g}
                type="button"
                className="lib-chip active"
                onClick={() => setTags(tags.filter((x) => x !== g))}
              >
                {g} <X size={12} />
              </button>
            ))}
          </div>
          <input
            autoFocus
            className="lib-input"
            aria-label={t.libTagPlaceholder}
            placeholder={t.libTagPlaceholder}
            value={text}
            maxLength={40}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' || e.key === ',') {
                e.preventDefault();
                add(text);
              }
            }}
          />
          {known.some((k) => !tags.includes(k)) && (
            <div className="lib-chips">
              {known
                .filter((k) => !tags.includes(k))
                .slice(0, 24)
                .map((k) => (
                  <button key={k} type="button" className="lib-chip" onClick={() => add(k)}>
                    {k}
                  </button>
                ))}
            </div>
          )}
          <button type="button" className="np-create-btn" disabled={loaded !== 'ok'} onClick={save}>
            {t.libSave}
          </button>
        </div>
      </div>
    </ModalOverlay>
  );
}
