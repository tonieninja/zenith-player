import { useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { pushToast } from '../components/Toast';
import { currentLang, translations } from '../i18n';

type DbHealth = 'restored' | 'fresh' | 'unavailable';

export function useDbHealth() {
  useEffect(() => {
    // uszkodzona albo zablokowana baza wyłączała historię i bibliotekę bez słowa
    const tell = (h: DbHealth | null) => {
      const tr = translations[currentLang()];
      if (h === 'restored') pushToast(tr.dbRestored, 'info', 12000);
      else if (h === 'fresh') pushToast(tr.dbFresh, 'error', 15000);
      else if (h === 'unavailable')
        pushToast(tr.dbUnavailable, 'error', 20000, {
          label: tr.retry,
          labelKey: 'retry',
          onClick: () =>
            void invoke<DbHealth | null>('db_retry')
              .then((r) => (r ? tell(r) : pushToast(translations[currentLang()].dbBack, 'success')))
              .catch(() => undefined),
        });
    };
    void invoke<DbHealth | null>('db_notice')
      .then(tell)
      .catch(() => undefined);
  }, []);
}
