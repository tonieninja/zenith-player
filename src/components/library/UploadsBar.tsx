import { Upload, X } from 'lucide-react';
import { addUploads, stopUploads, type UploadProgress } from '../../api/uploads';
import { errorText, type Language, type Strings } from '../../i18n';
import { pushToast } from '../Toast';

/** Wgrywanie plików na konto YouTube Music: przycisk albo postęp z przerwaniem. */
export function UploadsBar({
  now,
  lang,
  t,
}: {
  now: UploadProgress | null;
  lang: Language;
  t: Strings;
}) {
  if (!now)
    return (
      <button
        type="button"
        className="library-newpl-btn"
        onClick={() => void addUploads(lang).catch((e) => pushToast(errorText(t, e), 'error'))}
      >
        <Upload size={15} /> {t.upAdd}
      </button>
    );
  const text = t.upProgress
    .replace('{n}', String(now.done + 1))
    .replace('{total}', String(now.total))
    .replace('{percent}', String(now.percent));
  return (
    <div className="uploads-bar">
      <progress
        max={now.total}
        value={now.done + now.percent / 100}
        aria-label={t.upAdd}
        aria-valuetext={text}
      />
      <span>{text}</span>
      <button type="button" className="np-cancel-btn" onClick={() => void stopUploads()}>
        <X size={15} /> {t.upStop}
      </button>
    </div>
  );
}
