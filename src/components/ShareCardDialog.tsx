import { useEffect, useRef, useState } from 'react';
import { X } from 'lucide-react';
import { errorText, translations, type Language } from '../i18n';
import {
  CARD,
  FRAMES,
  FRAME_MS,
  QUOTE_MAX,
  cardPng,
  copyPngToClipboard,
  drawCardBase,
  drawCardFrame,
  loadCardFont,
  loadCover,
  saveCardGif,
  saveCardPng,
  type ShareCard,
} from '../plugins/shareCard';
import type { NowPlayingInfo } from '../plugins/types';
import { reducedMotion } from '../utils/motion';
import { ModalOverlay } from './ui/ModalOverlay';
import { pushToast } from './Toast';

const LOOP_MS = FRAMES * FRAME_MS;

export function ShareCardDialog({
  lang,
  info,
  onClose,
}: {
  lang: Language;
  info: NowPlayingInfo;
  onClose: () => void;
}) {
  const t = translations[lang];
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [cover, setCover] = useState<HTMLImageElement | null | undefined>(undefined);
  const [quote, setQuote] = useState('');
  const [busy, setBusy] = useState(false);
  const card: ShareCard = { info, cover: cover ?? null, quote };

  useEffect(() => {
    let alive = true;
    void Promise.all([loadCover(info.coverUrl), loadCardFont(`${info.title} ${info.artist}`)]).then(
      ([img]) => alive && setCover(img)
    );
    return () => {
      alive = false;
    };
  }, [info]);

  useEffect(() => {
    const ctx = canvasRef.current?.getContext('2d');
    if (!ctx || cover === undefined) return;
    const shown = { info, cover, quote };
    const base = drawCardBase(shown);
    const draw = () => drawCardFrame(ctx, base, shown, (performance.now() % LOOP_MS) / LOOP_MS);
    if (reducedMotion()) return drawCardFrame(ctx, base, shown, 0);
    draw();
    const id = window.setInterval(draw, FRAME_MS);
    return () => window.clearInterval(id);
  }, [info, cover, quote]);

  const run = (job: () => Promise<string>) => {
    setBusy(true);
    void job()
      .then(
        (done) => pushToast(done, 'success', 6000),
        (e) => pushToast(errorText(t, e), 'error')
      )
      .finally(() => setBusy(false));
  };
  const copy = async () => {
    if (!(await copyPngToClipboard(await cardPng(card)))) throw new Error(t.shareCardFailed);
    return t.shareCardCopied;
  };
  const saved = async (job: Promise<string>) => {
    const path = await job;
    return t.pmExportSaved.replace('{path}', () => path);
  };

  return (
    <ModalOverlay onClick={onClose} onEscape={onClose}>
      <div
        className="glass-modal-container share-card-dialog"
        data-testid="share-card"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <h2>{t.shareCard}</h2>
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
        <div className="modal-body np-modal-body">
          <canvas
            ref={canvasRef}
            width={CARD}
            height={CARD}
            role="img"
            aria-label={`${info.artist} - ${info.title}`}
          />
          <label className="np-field">
            <span className="np-field-label">{t.shareCardQuote}</span>
            <input
              className="settings-text-input np-input"
              type="text"
              value={quote}
              maxLength={QUOTE_MAX}
              onChange={(e) => setQuote(e.target.value)}
            />
          </label>
          <div className="np-actions">
            <button
              type="button"
              className="np-cancel-btn"
              disabled={busy}
              onClick={() => run(() => saved(saveCardGif(card)))}
            >
              {t.shareCardGif}
            </button>
            <button
              type="button"
              className="np-cancel-btn"
              disabled={busy}
              onClick={() => run(() => saved(saveCardPng(card)))}
            >
              {t.shareCardPng}
            </button>
            <button
              type="button"
              className="np-create-btn"
              disabled={busy}
              onClick={() => run(copy)}
            >
              {t.shareCardCopy}
            </button>
          </div>
        </div>
      </div>
    </ModalOverlay>
  );
}
