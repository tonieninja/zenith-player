import { type RefObject, useCallback, useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { getRadioTracks, getRelatedTracks, type RadioTune, type Track } from '../api/youtube';
import type { RadioState } from '../components/queue/RadioChips';
import { useLatest } from '../hooks/useLatest';
import type { Language } from '../i18n';
import { pluginManager } from '../plugins';
import { readBlocked } from '../plugins/blockArtists';
import { PLAN_CHANGED_EVENT } from '../plugins/crossfade';
import { checkExplicit, dropExplicit } from '../plugins/hideExplicit';
import { autoplaySimilar } from '../utils/queue';
import type { Playback } from './usePlayback';
import type { PlayerState } from './usePlayerState';

interface AutoplayRadioDeps {
  player: PlayerState;
  lang: Language;
  playback: Playback;
  radioRef: RefObject<RadioState | null>;
}

export function useAutoplayRadio({ player, lang, playback, radioRef }: AutoplayRadioDeps) {
  const { queueRef, queueIndexRef, setQueue } = player;
  const { extendRadioRef } = playback;
  const autoplayOn = autoplaySimilar.useValue();
  useEffect(() => {
    window.dispatchEvent(new Event(PLAN_CHANGED_EVENT));
  }, [autoplayOn]);

  const radioForRef = useRef<string | null>(null);
  const tailRef = useRef<{ id: string; end: number | null } | null>(null);
  const radioLangRef = useLatest(lang);
  const radioBusyRef = useRef<Promise<number> | null>(null);
  // najwyżej 25 utworów podobnych do bieżącego, których nie ma w kolejce
  const similarTo = useCallback(
    async (cur: Track, q: Track[], tune?: RadioTune) => {
      // Rust odsiewa remiksy tej samej piosenki, świeżo grane i pomijane; bez niego zostaje surowe radio
      const smartPick = async (seed: Track, list: Track[]) => {
        const pick = (t: Track) => ({ id: t.id, title: t.title, artist: t.artist });
        const ids = await invoke<string[]>('smart_queue', {
          seed: pick(seed),
          candidates: list.map(pick),
          exclude: q.slice(-200).map((t) => t.id),
          blockedArtists: pluginManager.isEnabled('block-artists') ? readBlocked() : [],
          limit: 25,
        }).catch(() => null);
        if (!ids) return list;
        const byId = new Map(list.map((t) => [t.id, t]));
        return ids.flatMap((id) => byId.get(id) ?? []);
      };
      const have = new Set(q.map((t) => t.id));
      const fresh = (list: Track[]) => list.filter((t) => t.type === 'track' && !have.has(t.id));
      let more = fresh(
        await getRadioTracks(cur.id, radioLangRef.current, false, tune).catch(() => [])
      );
      if (more.length === 0) {
        const who = (cur.artist || '').split(' • ')[0];
        more = fresh(
          await getRelatedTracks(`${cur.title} ${who}`.trim(), radioLangRef.current, cur.id).catch(
            () => []
          )
        );
      }
      more = await smartPick(cur, more);
      await checkExplicit(more);
      return dropExplicit(more).slice(0, 25);
    },
    [radioLangRef]
  );
  const extendQueueWithRadio = useCallback((): Promise<number> => {
    if (!autoplaySimilar.get()) return Promise.resolve(0);
    if (radioBusyRef.current) return radioBusyRef.current;
    const job = (async () => {
      const q = queueRef.current;
      const cur = q[queueIndexRef.current] ?? q[q.length - 1];
      if (!cur) return 0;
      const r = radioRef.current;
      const more = await similarTo(cur, q, r?.tuned ? r.chips[r.active] : undefined);
      const latest = queueRef.current;
      // w trakcie pobierania włączono inną kolejkę; radio starego utworu nie może się do niej dokleić
      if (more.length === 0 || !latest.some((t) => t.id === cur.id)) return 0;
      const next = [
        ...latest,
        ...more
          .filter((t) => !latest.some((x) => x.id === t.id))
          .map((t) => ({ ...t, similar: true })),
      ];
      queueRef.current = next;
      setQueue(next);
      return next.length - latest.length;
    })();
    radioBusyRef.current = job;
    void job.finally(() => {
      radioBusyRef.current = null;
    });
    return job;
  }, [queueIndexRef, queueRef, radioRef, setQueue, similarTo]);
  extendRadioRef.current = extendQueueWithRadio;

  return { radioForRef, tailRef, radioLangRef, similarTo, extendQueueWithRadio };
}

export type AutoplayRadio = ReturnType<typeof useAutoplayRadio>;
