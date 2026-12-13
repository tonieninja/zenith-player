import { invoke } from '@tauri-apps/api/core';
import { openUrl } from '@tauri-apps/plugin-opener';

export const GITHUB_REPO = 'tonieninja/zenith-player';

export type LogLevel = 'error' | 'warn' | 'info' | 'debug';
export type LogEntry = { seq: number; t: number; level: LogLevel; msg: string };
export type SystemInfo = {
  version: string;
  system: string;
  webview: string;
  desktop: string | null;
  formOs: string;
  formInstall: string;
  crashes: LogEntry[];
};

// GitHub odrzuca treść zgłoszenia powyżej 65536 znaków, a reszta pól też musi się zmieścić
const MAX_REPORT = 55_000;

const RANK: Record<LogLevel, number> = { error: 0, warn: 1, info: 2, debug: 3 };

// poziom działa jak próg: przy ostrzeżeniach widać też błędy
export function filterLogs(list: LogEntry[], min: LogLevel): LogEntry[] {
  return list.filter((e) => RANK[e.level] <= RANK[min]);
}

const pad = (n: number) => String(n).padStart(2, '0');

export function formatLog(e: LogEntry): string {
  const d = new Date(e.t * 1000);
  const day = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  const time = `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
  return `${day} ${time} ${e.level.toUpperCase().padEnd(5)} ${e.msg}`;
}

function enabledPlugins(): string {
  try {
    const all = JSON.parse(localStorage.getItem('zenith_plugins_enabled') || '{}') as object;
    const on = Object.entries(all).filter(([, v]) => v);
    return on.map(([id]) => id).join(', ') || 'none';
  } catch {
    return '?';
  }
}

export function reportText(info: SystemInfo, logs: LogEntry[]): string {
  const desktop = info.desktop ? ` · ${info.desktop}` : '';
  const head = [
    `Zenith ${info.version} · ${info.system} · ${info.formInstall} · WebView ${info.webview}${desktop}`,
    `Plugins: ${enabledPlugins()}`,
    '',
    `Crashes: ${info.crashes.length || 'none'}`,
    ...info.crashes.map(formatLog),
    '',
    'Log:',
  ].join('\n');
  // przy przycinaniu zostają najnowsze wpisy
  const lines: string[] = [];
  let left = MAX_REPORT - head.length;
  for (let i = logs.length - 1; i >= 0; i -= 1) {
    const line = formatLog(logs[i]);
    left -= line.length + 1;
    if (left < 0) break;
    lines.push(line);
  }
  return [head, ...lines.reverse()].join('\n');
}

export function bugUrl(info: SystemInfo): string {
  const q = new URLSearchParams({
    template: 'bug.yml',
    version: info.version,
    os: info.formOs,
    install: info.formInstall,
  });
  if (info.desktop) q.set('desktop', `${info.system}, ${info.desktop}`);
  return `https://github.com/${GITHUB_REPO}/issues/new?${q}`;
}

/** Rust anonimizuje wpisy przy zapisie, więc kopia jest bezpieczna także bez oglądania listy. */
export async function copyReport(min: LogLevel = 'debug'): Promise<SystemInfo> {
  const [info, logs] = await Promise.all([
    invoke<SystemInfo>('diag_system'),
    invoke<LogEntry[]>('diag_logs'),
  ]);
  await navigator.clipboard.writeText(reportText(info, filterLogs(logs, min)));
  return info;
}

export async function reportProblem(): Promise<void> {
  await openUrl(bugUrl(await copyReport()));
}
