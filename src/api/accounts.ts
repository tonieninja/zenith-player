import { invoke } from '@tauri-apps/api/core';
import type { Language } from '../i18n';
import { getRememberLogin, type AccountProfile } from './youtube';

export interface AccountInfo {
  id: string;
  name: string;
  email: string;
  avatar: string;
  active: boolean;
}

/** Kanał zalogowanego: konto Google z tych samych ciasteczek (`authUser`) i jego konto marki (`pageId`). */
export interface ChannelInfo {
  authUser: number;
  pageId: string;
  syncId: string;
  name: string;
  handle: string | null;
  email: string | null;
  avatar: string | null;
  active: boolean;
}

// bez „zapamiętaj logowanie” lista kont żyje tylko w pamięci Rusta, jak sama sesja
const persist = () => getRememberLogin();

export function listAccounts(): Promise<AccountInfo[]> {
  return invoke<AccountInfo[]>('accounts_list').catch(() => []);
}

export function rememberAccount(p: AccountProfile): Promise<string> {
  return invoke<string>('accounts_remember', {
    name: p.name,
    email: p.email ?? '',
    avatar: p.avatarUrl ?? '',
    persist: persist(),
  });
}

export function switchAccount(id: string): Promise<void> {
  return invoke<void>('accounts_switch', { id, persist: persist() });
}

export function forgetAccount(id: string): Promise<void> {
  return invoke<void>('accounts_forget', { id, persist: persist() });
}

export function listChannels(lang: Language): Promise<ChannelInfo[]> {
  return invoke<ChannelInfo[]>('account_channels', { lang });
}

export function pickChannel({ authUser, pageId, syncId }: ChannelInfo): Promise<void> {
  const channel = { authUser, pageId, syncId };
  return invoke<void>('accounts_use_channel', { channel, persist: persist() });
}
