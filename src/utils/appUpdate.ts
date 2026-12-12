import type { Update } from '@tauri-apps/plugin-updater';
import { fetch } from '@tauri-apps/plugin-http';
import { Channel, invoke } from '@tauri-apps/api/core';

export const GITHUB_REPO = 'tonieninja/zenith-player';
export const GITHUB_RELEASES = `https://github.com/${GITHUB_REPO}/releases`;
export const DONATE_URL = 'https://buymeacoffee.com/tonieninja';

function parseVer(v: string): number[] {
  return v
    .replace(/^v/i, '')
    .split(/[.-]/)
    .map((p) => Number.parseInt(p, 10) || 0);
}

export function isNewerVersion(latest: string, current: string): boolean {
  const a = parseVer(latest);
  const b = parseVer(current);
  const n = Math.max(a.length, b.length);
  for (let i = 0; i < n; i += 1) {
    const d = (a[i] || 0) - (b[i] || 0);
    if (d !== 0) return d > 0;
  }
  return false;
}

export function classifyRelease(current: string, latest: string): 'newer' | 'current' | 'ahead' {
  if (isNewerVersion(latest, current)) return 'newer';
  if (isNewerVersion(current, latest)) return 'ahead';
  return 'current';
}

export type UpdateCheck =
  | { status: 'newer'; tag: string; url: string }
  | { status: 'current'; tag: string }
  | { status: 'ahead'; tag: string }
  | { status: 'missing' };

const UPDATE_TIMEOUT_MS = 10000;

export async function checkGithubUpdate(currentVersion: string): Promise<UpdateCheck> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const timeout = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new Error('GitHub request timed out')), UPDATE_TIMEOUT_MS);
  });
  const res = await Promise.race([
    fetch(`https://api.github.com/repos/${GITHUB_REPO}/releases/latest`, {
      method: 'GET',
      connectTimeout: UPDATE_TIMEOUT_MS,
      headers: {
        Accept: 'application/vnd.github+json',
        'User-Agent': 'ZenithPlayer',
      },
    }),
    timeout,
  ]).finally(() => clearTimeout(timer));
  if (res.status === 404) return { status: 'missing' };
  if (!res.ok) throw new Error(`GitHub HTTP ${res.status}`);
  const data = JSON.parse(await res.text()) as { tag_name?: string; html_url?: string };
  const tag = String(data.tag_name || '').trim();
  if (!tag) return { status: 'missing' };
  const url = data.html_url || `${GITHUB_RELEASES}/latest`;
  const kind = classifyRelease(currentVersion, tag);
  if (kind === 'newer') return { status: 'newer', tag, url };
  if (kind === 'ahead') return { status: 'ahead', tag };
  return { status: 'current', tag };
}

let pendingUpdate: Update | null = null;
let portablePending = false;
let portable: Promise<boolean> | null = null;

export function isPortableApp(): Promise<boolean> {
  if (!portable) portable = invoke<boolean>('app_is_portable').catch(() => false);
  return portable;
}

let rpmBlocked: Promise<boolean> | null = null;

export function isRpmUpdateBlocked(): Promise<boolean> {
  if (!rpmBlocked) rpmBlocked = invoke<boolean>('rpm_update_blocked').catch(() => false);
  return rpmBlocked;
}

export type FoundUpdate = { version: string; notes?: string | null };

export async function checkSignedUpdate(currentVersion?: string): Promise<FoundUpdate | null> {
  try {
    // zwykły check pobrałby instalator NSIS, który instaluje obok, a plik portable zostaje w starej wersji
    if (await isPortableApp()) {
      const found = await invoke<{ version: string | null; notes: string | null } | null>(
        'portable_update_check'
      );
      const version = found?.version;
      portablePending = !!version && (!currentVersion || isNewerVersion(version, currentVersion));
      return portablePending && version ? { version, notes: found?.notes } : null;
    }
    // null przekazuje sprawdzanie do GitHuba, który pokaże link do wydania zamiast nieudanej instalacji
    if (await isRpmUpdateBlocked()) return null;
    const { check } = await import('@tauri-apps/plugin-updater');
    const upd = await check({ timeout: UPDATE_TIMEOUT_MS });
    if (upd && currentVersion && !isNewerVersion(upd.version, currentVersion)) {
      pendingUpdate = null;
      return null;
    }
    pendingUpdate = upd;
    return upd ? { version: upd.version, notes: upd.body } : null;
  } catch {
    return null;
  }
}

const AUTO_INSTALL_KEY = 'zenith_auto_update_install';
let staged: string | null = null;

export function getAutoInstall(): boolean {
  return localStorage.getItem(AUTO_INSTALL_KEY) !== '0';
}

export function setAutoInstall(on: boolean): void {
  localStorage.setItem(AUTO_INSTALL_KEY, on ? '1' : '0');
  if (on) return;
  staged = null;
  void invoke('auto_update_forget').catch(() => undefined);
}

// null, gdy wyłączone albo paczka instaluje się tylko z hasłem (deb, rpm, msi); wtedy zostaje zwykły przycisk.
// 'none': latest.json już pobrany i nowszej wersji nie ma, więc drugie sprawdzenie byłoby tym samym zapytaniem
export async function stageUpdateSilently(): Promise<
  (FoundUpdate & { fresh: boolean }) | 'none' | null
> {
  if (!getAutoInstall()) return null;
  const r = await invoke<{ checked: boolean; version: string | null; notes: string | null }>(
    'auto_update_prepare'
  ).catch(() => null);
  if (!r?.checked) return null;
  const version = r.version;
  const fresh = !!version && version !== staged;
  staged = version;
  return version ? { version, notes: r.notes, fresh } : 'none';
}

export async function installPendingUpdate(
  onProgress?: (pct: number | null) => void,
  beforeInstall?: () => Promise<unknown>
): Promise<void> {
  // pobrana już wersja instaluje się przy wyjściu, więc wystarczy zamknąć i uruchomić ponownie
  if (staged) {
    await invoke('auto_update_restart');
    return;
  }
  if (portablePending) {
    const progress = new Channel<number | null>();
    progress.onmessage = (pct) => onProgress?.(pct);
    await invoke('portable_update_install', { onProgress: progress });
    return;
  }
  const upd = pendingUpdate;
  if (!upd) throw new Error('no update');
  let total = 0;
  let got = 0;
  await upd.download((ev) => {
    if (ev.event === 'Started') total = ev.data.contentLength || 0;
    else if (ev.event === 'Progress') {
      got += ev.data.chunkLength;
      onProgress?.(total ? Math.min(100, Math.round((got * 100) / total)) : null);
    }
  });
  // na Windows install() od razu kończy proces
  await beforeInstall?.();
  await upd.install();
  const { relaunch } = await import('@tauri-apps/plugin-process');
  await relaunch();
}
