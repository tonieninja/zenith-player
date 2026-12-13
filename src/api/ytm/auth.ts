import { invoke } from '@tauri-apps/api/core';
import type { Language } from '../../i18n';
import { storedFlag } from '../../lyrics/flag';

// ciasteczko konta zna tylko backend, więc tu pamiętamy sam fakt zalogowania
let signedInCache: { value: boolean; ts: number } | null = null;
const SIGNED_IN_TTL = 45 * 1000;

export function clearAuthCache() {
  signedInCache = null;
}

// null = IPC nie odpowiedział; takiego wyniku nie zapamiętujemy, bo udawałby wylogowanie przez 45 s
const readSignedIn = () =>
  Promise.race([
    invoke<boolean>('ytm_signed_in'),
    new Promise<null>((resolve) => window.setTimeout(() => resolve(null), 8000)),
  ]).catch(() => null);

export async function isLoggedIn(): Promise<boolean> {
  if (signedInCache && Date.now() - signedInCache.ts < SIGNED_IN_TTL) return signedInCache.value;
  const value = await readSignedIn();
  if (typeof value !== 'boolean') return false;
  signedInCache = { value, ts: Date.now() };
  return value;
}

let lastVerifyNetworkError = false;
let lastVerifyInconclusive = false;
export function lastSessionCheckWasNetworkError(): boolean {
  return lastVerifyNetworkError;
}
export function lastSessionCheckWasInconclusive(): boolean {
  return lastVerifyInconclusive;
}

export async function verifyYtmSession(lang: Language): Promise<boolean> {
  lastVerifyNetworkError = false;
  lastVerifyInconclusive = false;
  if (!(await isLoggedIn())) return false;
  const state = await invoke<string>('ytm_session', { lang }).catch(() => 'network');
  lastVerifyNetworkError = state === 'network';
  lastVerifyInconclusive = state === 'inconclusive';
  return state === 'in';
}

export async function resolveLoginState(lang: Language, force = false): Promise<boolean> {
  if (force) clearAuthCache();
  if (!(await isLoggedIn())) return false;
  return verifyYtmSession(lang);
}

export async function waitForLogin(lang: Language, attempts = 5, gapMs = 700): Promise<boolean> {
  for (let i = 0; i < attempts; i += 1) {
    clearAuthCache();
    if (await resolveLoginState(lang)) return true;
    if (i < attempts - 1) await new Promise((r) => setTimeout(r, gapMs));
  }
  return false;
}

export interface AccountProfile {
  name: string;
  email?: string;
  avatarUrl?: string;
}

export async function getAccountProfile(lang: Language): Promise<AccountProfile | null> {
  return invoke<AccountProfile | null>('ytm_account', { lang }).catch(() => null);
}

export class SessionExpiredError extends Error {
  constructor() {
    super('session expired');
    this.name = 'SessionExpiredError';
  }
}

/** Komenda, która zmienia coś na koncie; wygasła sesja ma własny błąd, bo prosi o ponowne logowanie. */
export async function accountCall<T>(cmd: string, args: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e);
    if (message === 'session expired') throw new SessionExpiredError();
    throw new Error(message, { cause: e });
  }
}

/** Zmiana na koncie; zwraca id utworzonej playlisty albo link z zaproszeniem, jeśli odpowiedź go podała. */
export const ytmAction = (endpoint: string, body: Record<string, unknown>, lang: Language) =>
  accountCall<string | null>('ytm_action', { lang, endpoint, body });

const REMEMBER_LOGIN_KEY = 'zenith_remember_login';

export function getRememberLogin(): boolean {
  const v = localStorage.getItem(REMEMBER_LOGIN_KEY);
  if (v === null) return true;
  return v === '1';
}

export function setRememberLogin(enabled: boolean): void {
  localStorage.setItem(REMEMBER_LOGIN_KEY, enabled ? '1' : '0');
}

export const ageBypass = storedFlag('zenith_age_bypass', () => true);
