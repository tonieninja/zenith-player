import { useState } from 'react';
import type { translations } from '../../i18n';
import {
  clearPersistedQueue,
  getQueueStart,
  setQueueStart,
  type QueueStart,
} from '../../plugins/queuePersist';
import { rememberFlags } from '../../plugins/rememberSession';
import { getFixedVolume, setFixedVolume } from '../../plugins/rememberVolume';
import { Select } from '../ui/Select';
import { FlagRow } from './MiniPlayerSettings';

type T = (typeof translations)['en'];

// wyłączenie kasuje zapisaną kolejkę, żeby po ponownym włączeniu nie wróciła sprzed tygodni
const queueFlag = {
  ...rememberFlags.queue,
  set(on: boolean) {
    rememberFlags.queue.set(on);
    if (!on) clearPersistedQueue();
  },
};

export function RememberSettings({ t }: { t: T }) {
  const queueOn = rememberFlags.queue.useValue();
  const volumeOn = rememberFlags.volume.useValue();
  const [queueStart, setQueueStartState] = useState(getQueueStart);
  const [fixedVol, setFixedVolState] = useState(() => Math.round(getFixedVolume() * 100));
  return (
    <div className="plugin-setting-col" data-testid="remember-settings">
      <FlagRow flag={queueFlag} label={t.rememberQueue} desc={t.rememberQueueDesc} />
      {queueOn && (
        <>
          <div className="plugin-setting-row">
            <div className="plugin-setting-label">
              <span>{t.queueStart}</span>
              <span className="plugin-desc">{t.queueStartDesc}</span>
            </div>
            <Select
              value={queueStart}
              ariaLabel={t.queueStart}
              options={[
                { value: 'last' as QueueStart, label: t.queueStartLast },
                { value: 'play' as QueueStart, label: t.queueStartPlay },
                { value: 'pause' as QueueStart, label: t.queueStartPause },
              ]}
              onChange={(v) => {
                setQueueStartState(v);
                setQueueStart(v);
              }}
            />
          </div>
          <FlagRow flag={rememberFlags.shuffle} label={t.rememberShuffle} />
        </>
      )}
      <FlagRow flag={rememberFlags.loop} label={t.rememberLoop} />
      <FlagRow flag={rememberFlags.volume} label={t.rememberVolume} />
      {!volumeOn && (
        <div className="plugin-setting-row">
          <div className="plugin-setting-label">
            <span>{t.fixedVolumeLevel}</span>
          </div>
          <div className="crossfade-secs-control">
            <input
              type="range"
              min={0}
              max={100}
              step={1}
              value={fixedVol}
              aria-label={t.fixedVolumeLevel}
              onChange={(e) => {
                const v = Number(e.target.value);
                setFixedVolState(v);
                setFixedVolume(v / 100);
              }}
            />
            <span className="crossfade-secs-value">{fixedVol}%</span>
          </div>
        </div>
      )}
      <FlagRow flag={rememberFlags.muted} label={t.rememberMuted} />
      <FlagRow flag={rememberFlags.remaining} label={t.rememberRemaining} />
    </div>
  );
}
