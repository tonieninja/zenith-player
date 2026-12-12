import { Cast, Loader2 } from 'lucide-react';
import { useState } from 'react';
import { isMac } from '../../utils/auxWindow';
import { handoffPull, handoffSend, relayStatus, type RelayPeer } from '../../api/relay';
import { pushToast } from '../Toast';
import { PopoverMenu, type PopoverItem } from '../ui/PopoverMenu';
import { castDeviceLabel, type CastDevice, type CastStatus } from '../../hooks/useCast';

export function CastButton({
  status,
  devices,
  scanning,
  onScan,
  onPick,
  onStop,
  onPhone,
  t,
}: {
  status: CastStatus | null;
  devices: CastDevice[];
  scanning: boolean;
  onScan: () => void;
  onPick: (device: CastDevice) => void;
  onStop: () => void;
  /** Pozycja prowadząca do pilota w ustawieniach. */
  onPhone?: () => void;
  t: Record<string, string>;
}) {
  const [peers, setPeers] = useState<RelayPeer[]>([]);
  const casting = status !== null;
  const label = casting ? t.castingTo.replace('{device}', () => status.device) : t.castTo;
  const items: PopoverItem[] = devices
    .filter((d) => d.name !== status?.device)
    .map((d) => ({ key: d.id, label: castDeviceLabel(d), onSelect: () => onPick(d) }));
  if (casting) items.push({ key: 'stop', label: t.castStop, danger: true, onSelect: onStop });
  const fail = () => pushToast(t.handoffFailed, 'error');
  for (const p of peers) {
    items.push(
      {
        key: `send-${p.id}`,
        label: t.handoffSendTo.replace('{device}', () => p.name),
        onSelect: () => void handoffSend(p.id).catch(fail),
      },
      {
        key: `pull-${p.id}`,
        label: t.handoffTakeFrom.replace('{device}', () => p.name),
        onSelect: () => void handoffPull(p.id).catch(fail),
      }
    );
  }
  const open = () => {
    onScan();
    // połączone komputery czyta dopiero otwarte menu, bo przycisk siedzi w pasku przez cały czas
    void relayStatus()
      .then((s) => setPeers(s.peers))
      .catch(() => setPeers([]));
  };
  if (!scanning && devices.length === 0)
    items.unshift({
      key: 'rescan',
      section: isMac() ? `${t.castNoDevices} ${t.castMacPermission}` : t.castNoDevices,
      label: t.castSearchAgain,
      keepOpen: true,
      onSelect: open,
    });
  if (onPhone)
    items.push({ key: 'phone', label: t['pluginName_remote-control'], onSelect: onPhone });
  const header = scanning ? (
    <>
      <Loader2 size={14} className="spin-icon" aria-hidden />
      <span>{t.castSearching}</span>
    </>
  ) : casting ? (
    <span>{label}</span>
  ) : null;
  return (
    <PopoverMenu
      className="cast-popover"
      triggerClassName={`extra-icon-btn cast-btn${casting ? ' active' : ''}`}
      ariaLabel={label}
      trigger={<Cast size={20} />}
      items={items}
      header={header}
      onOpen={open}
    />
  );
}
