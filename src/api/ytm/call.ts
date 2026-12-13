import { invoke } from '@tauri-apps/api/core';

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
