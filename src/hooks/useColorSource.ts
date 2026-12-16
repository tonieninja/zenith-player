import { invoke } from '@tauri-apps/api/core';
import { useEffect, useSyncExternalStore } from 'react';
import { onSource, readSource, setSystemAccent } from '../utils/appearance';

export function useColorSource() {
  const source = useSyncExternalStore(onSource, readSource);
  useEffect(() => {
    if (source !== 'system') return;
    const read = () =>
      void invoke<string | null>('system_accent').then(setSystemAccent, () => undefined);
    read();
    window.addEventListener('focus', read);
    return () => window.removeEventListener('focus', read);
  }, [source]);
  return source;
}
