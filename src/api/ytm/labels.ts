import { invoke } from '@tauri-apps/api/core';
import { Language, translations } from '../../i18n';

// tłumaczenia ma tylko frontend, a parser w backendzie potrzebuje kilku tekstów zastępczych
export const labels = (lang: Language) => {
  const t = translations[lang];
  return {
    unknownTrack: t.unknownTrack,
    variousArtists: t.variousArtists,
    sectionTitle: t.defaultSectionTitle,
    searchResults: t.searchResults,
  };
};

export async function invokeWithTimeout<T>(
  cmd: string,
  args?: Record<string, unknown>,
  ms = 15000
): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([
      invoke<T>(cmd, args),
      new Promise<T>((_, reject) => {
        timer = setTimeout(() => reject(new Error(`invoke ${cmd} timed out`)), ms);
      }),
    ]);
  } finally {
    if (timer) clearTimeout(timer);
  }
}

// backend odrzuca zapytanie samym tekstem, a wywołujący czytają e.message
export const ytm = <T>(cmd: string, args: Record<string, unknown>) =>
  invoke<T>(cmd, args).catch((e: unknown) => {
    throw e instanceof Error ? e : new Error(String(e));
  });
