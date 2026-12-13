import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import { storedFlag } from './flag';
import { wantsFurigana, type Ruby } from './romanize';

export const romanizeLyrics = storedFlag('zenith_lyrics_romanize');
export const furiganaLyrics = storedFlag('zenith_lyrics_furigana');
export const translateLyrics = storedFlag('zenith_lyrics_translate');

export interface LineExtras {
  roman?: string;
  trans?: string;
  ruby?: Ruby;
}

// wynik jednego polecenia: wpis na linię tekstu, null, gdy nie ma czego pokazać
type Lines<T> = (T | null)[];

const cache = new Map<string, Promise<Lines<unknown>>>();

function cached<T>(key: string, run: () => Promise<Lines<T>>): Promise<Lines<T>> {
  let p = cache.get(key) as Promise<Lines<T>> | undefined;
  if (!p) {
    p = run().catch((e) => {
      // błąd nie zostaje w cache, żeby kolejne otwarcie piosenki spróbowało jeszcze raz
      cache.delete(key);
      console.error('[Zenith] lyrics extras failed', e);
      return [];
    });
    cache.set(key, p);
    if (cache.size > 40) cache.delete(cache.keys().next().value as string);
  }
  return p;
}

const RETRY_MS = 5000;
const RETRIES = 3;

function useExtra<T>(on: boolean, key: string, run: () => Promise<Lines<T>>): Lines<T> {
  const [got, setGot] = useState<{ key: string; lines: Lines<T> } | null>(null);
  const [tries, setTries] = useState({ key: '', n: 0 });
  const attempt = tries.key === key ? tries.n : 0;
  useEffect(() => {
    if (!on) return;
    let alive = true;
    let retry = 0;
    void cached(key, run).then((lines) => {
      if (!alive) return;
      setGot({ key, lines });
      // udany wynik ma wpis na każdą linię, więc pusty to błąd sieci
      if (!lines.length && attempt < RETRIES) {
        retry = window.setTimeout(() => setTries({ key, n: attempt + 1 }), RETRY_MS);
      }
    });
    return () => {
      alive = false;
      window.clearTimeout(retry);
    };
    // run wynika z key, a nowa funkcja w każdym renderze odpalałaby efekt w kółko
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [on, key, attempt]);
  return on && got?.key === key ? got.lines : [];
}

export function useLyricsExtras(texts: string[], translateTo: string): LineExtras[] {
  const joined = texts.join('\n');
  const lines = joined.split('\n');
  const roman = useExtra(romanizeLyrics.useValue() && !!joined, `r:${joined}`, () =>
    invoke<Lines<string>>('romanize_lyrics', { lines })
  );
  const trans = useExtra(translateLyrics.useValue() && !!joined, `t:${translateTo}:${joined}`, () =>
    invoke<Lines<string>>('translate_lyrics', { lines, to: translateTo })
  );
  const ruby = useExtra(furiganaLyrics.useValue() && wantsFurigana(joined), `f:${joined}`, () =>
    invoke<Lines<Ruby>>('furigana_lyrics', { lines })
  );
  if (!roman.length && !trans.length && !ruby.length) return [];
  return texts.map((_, i) => ({
    roman: roman[i] ?? undefined,
    trans: trans[i] ?? undefined,
    ruby: ruby[i] ?? undefined,
  }));
}
