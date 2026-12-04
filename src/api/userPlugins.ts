import { invoke } from '@tauri-apps/api/core';

export type UserPlugin = {
  id: string;
  name: string;
  version: string;
  author: string;
  description: string;
  permissions: string[];
  main: string;
  enabled: boolean;
  error: string | null;
};

export const listUserPlugins = () => invoke<UserPlugin[]>('user_plugins_list');

export const installUserPlugin = (path: string) =>
  invoke<UserPlugin[]>('user_plugins_install', { path });

export const setUserPluginEnabled = (id: string, on: boolean) =>
  invoke<UserPlugin[]>('user_plugins_set_enabled', { id, on });

export const removeUserPlugin = (id: string) => invoke<UserPlugin[]>('user_plugins_remove', { id });

export const pickPluginFolder = () => invoke<string | null>('local_pick_folder');
