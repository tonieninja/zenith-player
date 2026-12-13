import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { Strings } from '../../i18n';
import { isLinuxDesktop } from '../../utils/auxWindow';
import { ExternalLink } from '../ui/ExternalLink';

const GUIDE = 'https://github.com/tonieninja/zenith-player/blob/main/docs/TROUBLESHOOTING.md#linux';

const RULES: Record<string, string> = {
  hyprland: `# hyprland.conf (0.53+)
windowrule = match:title ^Zenith (Mini|Lyrics).*, float on, pin on

-- hyprland.lua (0.55+)
hl.window_rule({ match = { title = "^Zenith (Mini|Lyrics).*" }, float = true, pin = true })`,
  sway: 'for_window [title="^Zenith (Mini|Lyrics)"] floating enable, sticky enable',
};

type Limits = { noPin: string | null; noHotkeys: boolean; noPad: boolean; noKeyring: boolean };

/** Droga ręczna tam, gdzie pulpit Linuksa nie pozwala aplikacji zrobić tego samej. */
export function LinuxNote({ t, about }: { t: Strings; about: keyof Limits }) {
  const [limits, setLimits] = useState<Limits | null>(null);
  useEffect(() => {
    if (!isLinuxDesktop()) return;
    let alive = true;
    invoke<Limits>('linux_limits')
      .then((l) => alive && setLimits(l))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, []);

  if (about === 'noHotkeys') {
    return limits?.noHotkeys ? <p className="plugin-desc">{t.hkNoPortal}</p> : null;
  }
  if (about === 'noKeyring') {
    return limits?.noKeyring ? <p className="plugin-desc">{t.keyringNone}</p> : null;
  }
  if (about === 'noPad') {
    if (!limits?.noPad) return null;
    return (
      <p className="plugin-desc">
        {t.dualSenseNoAccess} <ExternalLink href={GUIDE}>{t.linuxGuide}</ExternalLink>
      </p>
    );
  }
  if (typeof limits?.noPin !== 'string') return null;
  const rules = RULES[limits.noPin];
  const how = rules
    ? t.waylandPinRules
    : limits.noPin.includes('gnome')
      ? t.waylandPinGnome
      : t.waylandPinOther;
  return (
    <div data-testid="wayland-pin-note">
      <p className="plugin-desc">
        {t.waylandPin} {how}
      </p>
      {rules && <pre className="plugin-desc linux-rules">{rules}</pre>}
    </div>
  );
}
