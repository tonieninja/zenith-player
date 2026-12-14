import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { errorText, translations, type Language, type Strings } from '../i18n';
import { EXCLUSIVE_KEY, OUTPUT_DEVICE_KEY, PAUSE_ON_LOSS_KEY } from '../audio/engine';
import { Toggle } from './AutostartSetting';
import { khz } from '../utils/playback';
import { Select } from './ui/Select';
import { pushToast } from './Toast';

const SYSTEM = '';

// shortcut: bit-perfect tylko przez WASAPI na Windows; na Linuksie następny krok to bezpośrednie ALSA hw:
export const exclusiveAvailable = () => /\bWindows\b/.test(navigator.userAgent);

export type ExclusiveNote = { reason: string; from: number; to: number };

/** Komunikat o tym, że silnik nie gra bit-perfect: odmowa trybu wyłącznego albo resampling. */
export function exclusiveNote(t: Strings, n: ExclusiveNote): string {
  const text: Record<string, string> = {
    busy: t.audioExclusiveBusy,
    denied: t.audioExclusiveDenied,
    format: t.audioExclusiveFormat,
    resampled: t.audioExclusiveResampled
      .replace('{from}', () => khz(n.from))
      .replace('{to}', () => khz(n.to)),
  };
  return text[n.reason] ?? t.audioExclusiveError;
}

export function resetAudioOutput(): Promise<unknown> {
  for (const k of [OUTPUT_DEVICE_KEY, EXCLUSIVE_KEY, PAUSE_ON_LOSS_KEY]) localStorage.removeItem(k);
  return Promise.allSettled([
    invoke('zaudio_set_output_device', { name: null }),
    invoke('zaudio_set_exclusive', { on: false }),
    invoke('zaudio_set_pause_on_loss', { on: false }),
  ]);
}

export function AudioOutputSettings({ lang }: { lang: Language }) {
  const t = translations[lang];
  const [devices, setDevices] = useState<[id: string, label: string][] | null>(null);
  const [value, setValue] = useState(() => localStorage.getItem(OUTPUT_DEVICE_KEY) ?? SYSTEM);
  const [exclusive, setExclusive] = useState(() => localStorage.getItem(EXCLUSIVE_KEY) === '1');
  const [pauseOnLoss, setPauseOnLoss] = useState(
    () => localStorage.getItem(PAUSE_ON_LOSS_KEY) === '1'
  );

  useEffect(() => {
    let alive = true;
    void invoke<[string, string][]>('zaudio_output_devices')
      .catch(() => [])
      .then((d) => alive && setDevices(d));
    return () => {
      alive = false;
    };
  }, []);

  const fail = (e: unknown) => pushToast(errorText(t, e), 'error');

  const choose = (name: string) => {
    setValue(name);
    if (name) localStorage.setItem(OUTPUT_DEVICE_KEY, name);
    else localStorage.removeItem(OUTPUT_DEVICE_KEY);
    void invoke('zaudio_set_output_device', { name: name || null }).catch(fail);
  };

  const toggleExclusive = () => {
    const on = !exclusive;
    setExclusive(on);
    if (on) localStorage.setItem(EXCLUSIVE_KEY, '1');
    else localStorage.removeItem(EXCLUSIVE_KEY);
    void invoke('zaudio_set_exclusive', { on }).catch(fail);
  };

  const togglePauseOnLoss = () => {
    const on = !pauseOnLoss;
    setPauseOnLoss(on);
    if (on) localStorage.setItem(PAUSE_ON_LOSS_KEY, '1');
    else localStorage.removeItem(PAUSE_ON_LOSS_KEY);
    void invoke('zaudio_set_pause_on_loss', { on }).catch(fail);
  };

  const list = devices ?? [];
  // odłączone urządzenie zostaje na liście z dopiskiem, żeby zapisany wybór nie znikał po cichu
  const missing = devices !== null && value !== SYSTEM && !list.some(([id]) => id === value);
  const options = [
    { value: SYSTEM, label: t.audioOutputSystem },
    ...list.map(([id, label]) => ({ value: id, label })),
    ...(missing
      ? [{ value, label: `${value.replace(/^sink:/, '')} (${t.audioOutputMissing})` }]
      : []),
  ];

  return (
    <>
      <div className="settings-row-item settings-toggle-row">
        <div className="settings-account-info">
          <span className="setting-label">{t.audioOutput}</span>
          <span className="plugin-desc">{t.audioOutputDesc}</span>
        </div>
        <Select value={value} options={options} onChange={choose} ariaLabel={t.audioOutput} />
      </div>
      <Toggle
        label={t.audioPauseOnLoss}
        desc={t.audioPauseOnLossDesc}
        on={pauseOnLoss}
        onChange={togglePauseOnLoss}
      />
      {exclusiveAvailable() && (
        <Toggle
          label={t.audioExclusive}
          desc={t.audioExclusiveDesc}
          on={exclusive}
          onChange={toggleExclusive}
        />
      )}
    </>
  );
}
