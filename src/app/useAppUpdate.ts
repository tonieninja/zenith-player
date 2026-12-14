import { type RefObject, useCallback, useEffect, useState } from 'react';
import { getVersion } from '@tauri-apps/api/app';
import { openUrl } from '@tauri-apps/plugin-opener';
import { pushToast } from '../components/Toast';
import { markUpdateShown, type UpdateOffer, updateShown } from '../components/UpdateDialog';
import { useLatest } from '../hooks/useLatest';
import { currentLang, type Language, type Strings, translations } from '../i18n';
import {
  betaUpdates,
  checkGithubUpdate,
  checkSignedUpdate,
  GITHUB_RELEASES,
  installPendingUpdate,
  isRpmUpdateBlocked,
  stageUpdateSilently,
} from '../utils/appUpdate';

interface AppUpdateDeps {
  lang: Language;
  t: Strings;
  saveAllRef: RefObject<() => Promise<unknown>>;
}

export function useAppUpdate({ lang, t, saveAllRef }: AppUpdateDeps) {
  const [appVersion, setAppVersion] = useState('1.0.0');
  const [updateBusy, setUpdateBusy] = useState(false);
  const [updateOffer, setUpdateOffer] = useState<UpdateOffer | null>(null);
  const [updateStatus, setUpdateStatus] = useState<{
    kind: 'newer' | 'current' | 'ahead' | 'unpublished' | 'failed';
    tag?: string;
    url?: string;
    installable?: boolean;
  } | null>(null);
  const [updateInstalling, setUpdateInstalling] = useState<number | null | false>(false);

  useEffect(() => {
    void getVersion().then(setAppVersion);
  }, []);

  // wynik sprawdzenia dotyczył poprzedniego kanału, a jego przycisk zainstalowałby stamtąd wersję
  const betaChannel = betaUpdates.useValue();
  useEffect(() => setUpdateStatus(null), [betaChannel]);
  const installAppUpdate = useCallback(async () => {
    if (updateInstalling !== false) return;
    setUpdateInstalling(null);
    pushToast(t.updateDownloading, 'info', 3200, undefined, { key: 'updateDownloading' });
    try {
      await installPendingUpdate(
        (pct) => setUpdateInstalling(pct),
        () => saveAllRef.current()
      );
    } catch {
      setUpdateInstalling(false);
      pushToast(
        t.updateInstallFailed,
        'error',
        8000,
        {
          label: t.openRelease,
          labelKey: 'openRelease',
          onClick: () =>
            void openUrl(betaUpdates.get() ? GITHUB_RELEASES : `${GITHUB_RELEASES}/latest`),
        },
        { key: 'updateInstallFailed' }
      );
    }
  }, [t, saveAllRef, updateInstalling]);
  const installAppUpdateRef = useLatest(installAppUpdate);

  const checkForAppUpdate = useCallback(async () => {
    if (updateBusy) return;
    setUpdateBusy(true);
    setUpdateStatus(null);
    try {
      let version = appVersion;
      const live = await getVersion().catch(() => '');
      if (live) {
        version = live;
        if (live !== appVersion) setAppVersion(live);
      }
      const tr = translations[lang];
      const signed = await checkSignedUpdate(version);
      if (signed) {
        setUpdateStatus({ kind: 'newer', tag: signed.version, installable: true });
        markUpdateShown(signed.version);
        setUpdateOffer({ tag: signed.version, notes: signed.notes, action: 'install' });
        return;
      }
      const result = await checkGithubUpdate(version);
      if (result.status === 'newer') {
        setUpdateStatus({ kind: 'newer', tag: result.tag, url: result.url });
        markUpdateShown(result.tag);
        setUpdateOffer({ tag: result.tag, action: 'link', url: result.url });
      } else if (result.status === 'ahead') {
        setUpdateStatus({ kind: 'ahead', tag: result.tag });
        pushToast(
          tr.updateAhead.replace('{current}', () => version).replace('{tag}', () => result.tag),
          'info',
          3200,
          undefined,
          { key: 'updateAhead', vars: { current: version, tag: result.tag } }
        );
      } else if (result.status === 'current') {
        setUpdateStatus({ kind: 'current', tag: result.tag });
        pushToast(tr.upToDate, 'success', 3200, undefined, { key: 'upToDate' });
      } else {
        setUpdateStatus({ kind: 'unpublished' });
        pushToast(tr.updateNotPublished, 'info', 3200, undefined, { key: 'updateNotPublished' });
      }
    } catch {
      setUpdateStatus({ kind: 'failed' });
      pushToast(translations[lang].updateCheckFailed, 'error', 3200, undefined, {
        key: 'updateCheckFailed',
      });
    } finally {
      setUpdateBusy(false);
    }
  }, [appVersion, lang, updateBusy]);

  // pierwsze wykrycie wersji otwiera okno z nowościami, kolejne sprawdzenia przypominają dymkiem
  const offerUpdateRef = useLatest((offer: UpdateOffer, remind: () => void) => {
    if (updateShown(offer.tag)) return remind();
    markUpdateShown(offer.tag);
    setUpdateOffer(offer);
  });

  useEffect(() => {
    if (import.meta.env.DEV || localStorage.getItem('zenith_auto_update_check') === '0') return;
    const run = () =>
      void (async () => {
        const tr = translations[currentLang()];
        const staged = await stageUpdateSilently();
        if (staged === 'none') return;
        if (staged) {
          setUpdateStatus({ kind: 'newer', tag: staged.version, installable: true });
          offerUpdateRef.current(
            { tag: staged.version, notes: staged.notes, action: 'restart' },
            () => {
              if (!staged.fresh) return;
              pushToast(
                tr.updateStaged.replace('{tag}', () => staged.version),
                'info',
                8000,
                {
                  label: tr.updateRestart,
                  labelKey: 'updateRestart',
                  onClick: () => void installAppUpdateRef.current(),
                },
                { key: 'updateStaged', vars: { tag: staged.version } }
              );
            }
          );
          return;
        }
        const version = await getVersion().catch(() => '');
        const u = await checkSignedUpdate(version || undefined);
        if (!u) {
          // rpm na Fedorze 45+ nie zainstaluje się sam, więc zostaje sam link do wydania
          if (!version || !(await isRpmUpdateBlocked())) return;
          const r = await checkGithubUpdate(version);
          if (r.status !== 'newer') return;
          setUpdateStatus({ kind: 'newer', tag: r.tag, url: r.url });
          offerUpdateRef.current({ tag: r.tag, action: 'link', url: r.url }, () =>
            pushToast(
              tr.updateAvailableTag.replace('{tag}', () => r.tag),
              'success',
              20000,
              undefined,
              {
                key: 'updateAvailableTag',
                vars: { tag: r.tag },
              }
            )
          );
          return;
        }
        setUpdateStatus({ kind: 'newer', tag: u.version, installable: true });
        offerUpdateRef.current({ tag: u.version, notes: u.notes, action: 'install' }, () =>
          pushToast(
            tr.updateAvailableTag.replace('{tag}', () => u.version),
            'success',
            20000,
            {
              label: tr.updateNow,
              labelKey: 'updateNow',
              onClick: () => void installAppUpdateRef.current(),
            },
            { key: 'updateAvailableTag', vars: { tag: u.version } }
          )
        );
      })();
    // zaraz po starcie, gdy okno skończy pierwsze wczytywanie; WebKit bez requestIdleCallback czeka 2 s
    const idle = 'requestIdleCallback' in window;
    const first = idle
      ? window.requestIdleCallback(run, { timeout: 4000 })
      : window.setTimeout(run, 2000);
    // aplikacja potrafi wisieć w zasobniku tygodniami, więc samo sprawdzenie przy starcie by nie wystarczyło
    const every = window.setInterval(run, 6 * 3600 * 1000);
    return () => {
      if (idle) window.cancelIdleCallback(first);
      else window.clearTimeout(first);
      window.clearInterval(every);
    };
  }, [installAppUpdateRef, offerUpdateRef]);

  return {
    appVersion,
    updateBusy,
    updateOffer,
    setUpdateOffer,
    updateStatus,
    updateInstalling,
    installAppUpdate,
    installAppUpdateRef,
    checkForAppUpdate,
  };
}

export type AppUpdate = ReturnType<typeof useAppUpdate>;
