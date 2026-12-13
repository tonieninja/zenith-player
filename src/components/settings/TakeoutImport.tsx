import { useState } from 'react';
import { errorText, type Language, type Strings } from '../../i18n';
import { importTakeout } from '../../plugins/playHistory';
import { pushToast } from '../Toast';
import { ExternalLink } from '../ui/ExternalLink';
import { OptionRow } from '../ui/OptionRow';

/** Historia z YouTube Music z pliku Google Takeout. */
export function TakeoutImport({ t, lang }: { t: Strings; lang: Language }) {
  const [busy, setBusy] = useState(false);
  const day = new Intl.DateTimeFormat(lang, { dateStyle: 'medium' });
  const importFile = async () => {
    setBusy(true);
    try {
      const r = await importTakeout();
      if (!r) return;
      if (!r.found) return pushToast(t.historyImportNone, 'error', 8000);
      pushToast(
        r.added
          ? t.historyImported
              .replace('{n}', () => r.added.toLocaleString(lang))
              .replace('{from}', () => day.format(r.from!))
              .replace('{to}', () => day.format(r.to!))
          : t.historyImportSame,
        r.added ? 'success' : 'info',
        8000
      );
    } catch (e) {
      pushToast(errorText(t, e), 'error');
    } finally {
      setBusy(false);
    }
  };
  return (
    <OptionRow
      label={t.historyImport}
      desc={
        <>
          {t.historyImportDesc}{' '}
          <ExternalLink href="https://takeout.google.com/settings/takeout/custom/youtube">
            Google Takeout
          </ExternalLink>
        </>
      }
    >
      <button
        type="button"
        className="np-cancel-btn"
        disabled={busy}
        aria-busy={busy}
        onClick={() => void importFile()}
      >
        {t.historyImportPick}
      </button>
    </OptionRow>
  );
}
