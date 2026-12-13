import { useEffect, useState } from 'react';
import { Check, UserCircle } from 'lucide-react';
import { listChannels, type ChannelInfo } from '../api/accounts';
import { translations, type Language } from '../i18n';
import { ModalOverlay } from './ui/ModalOverlay';
import './ChannelDialog.css';

/** Wybór kanału zalogowanego konta; `known` to lista pobrana już po logowaniu. */
export function ChannelDialog({
  known,
  lang,
  onPick,
  onClose,
}: {
  known: ChannelInfo[];
  lang: Language;
  onPick: (to: ChannelInfo, from?: ChannelInfo) => void;
  onClose: () => void;
}) {
  const t = translations[lang];
  const [list, setList] = useState(known);
  const [state, setState] = useState<'loading' | 'failed' | 'ready'>(
    known.length ? 'ready' : 'loading'
  );

  useEffect(() => {
    if (state !== 'loading') return;
    let alive = true;
    void listChannels(lang).then(
      (got) => {
        if (!alive) return;
        setList(got);
        setState(got.length ? 'ready' : 'failed');
      },
      () => alive && setState('failed')
    );
    return () => {
      alive = false;
    };
  }, [state, lang]);

  const note = {
    loading: t.accountChannelsLoading,
    failed: t.accountChannelsFailed,
    ready: list.length > 1 ? t.accountChannelsDesc : t.accountChannelsOne,
  }[state];

  return (
    <ModalOverlay onClick={onClose} onEscape={onClose} testId="channel-dialog">
      <div className="glass-modal-container" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>{t.accountChannels}</h2>
        </div>
        <div className="modal-body np-modal-body">
          <p className="plugin-desc" role="status">
            {note}
          </p>
          {list.length > 0 && (
            <div className="channel-list">
              {list.map((c) => (
                <button
                  key={`${c.authUser} ${c.pageId || c.name}`}
                  type="button"
                  className="channel-row"
                  aria-current={c.active || undefined}
                  onClick={() =>
                    c.active
                      ? onClose()
                      : onPick(
                          c,
                          list.find((x) => x.active)
                        )
                  }
                >
                  <span className="channel-avatar">
                    <UserCircle size={20} aria-hidden="true" />
                    {c.avatar && <img src={c.avatar} alt="" referrerPolicy="no-referrer" />}
                  </span>
                  <span className="channel-text">
                    <span className="channel-name">{c.name}</span>
                    <span className="channel-sub">
                      {[c.handle, c.email].filter(Boolean).join(' • ')}
                    </span>
                  </span>
                  {c.active && <Check size={18} aria-hidden="true" />}
                </button>
              ))}
            </div>
          )}
          <div className="np-actions">
            {state === 'failed' && (
              <button type="button" className="np-create-btn" onClick={() => setState('loading')}>
                {t.retry}
              </button>
            )}
            <button type="button" className="np-cancel-btn" onClick={onClose}>
              {t.winClose}
            </button>
          </div>
        </div>
      </div>
    </ModalOverlay>
  );
}
