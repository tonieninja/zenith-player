import { invoke } from '@tauri-apps/api/core';
import { getRememberLogin, type AccountProfile } from './youtube';

export interface AccountInfo {
  id: string;
  name: string;
  email: string;
  avatar: string;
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
