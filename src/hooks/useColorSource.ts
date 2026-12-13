import { invoke } from '@tauri-apps/api/core';
import { useEffect, useSyncExternalStore } from 'react';
import { onSource, readSource, setSystemAccent } from '../utils/appearance';

/** Skąd okno bierze kolory. Kolor systemu zmienia się poza Zenithem, więc po powrocie do okna jest czytany znowu. */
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
