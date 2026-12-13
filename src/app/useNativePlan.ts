import { type RefObject, useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { labels as ytmLabels, type Track } from '../api/youtube';
import { isNativeAudio } from '../audio/engine';
import type { RadioState } from '../components/queue/RadioChips';
import { useLatest } from '../hooks/useLatest';
import { currentLang, type Language, translations } from '../i18n';
import { guestLyricsConfig } from '../lyrics/prefs';
import { pluginManager } from '../plugins';
import { isBlocked, readBlocked } from '../plugins/blockArtists';
import {
  automix,
  gaplessAlbums,
  getCrossfadeSeconds,
  PLAN_CHANGED_EVENT,
} from '../plugins/crossfade';
import { getDiscordClientId } from '../plugins/discordPresence';
import { isHidden } from '../plugins/hiddenTracks';
import { lastfmPlugin } from '../plugins/lastfm';
import { listenbrainzPlugin } from '../plugins/listenbrainz';
import { isAiArtist } from '../plugins/skipAiMusic';
import { isDisliked } from '../plugins/skipDisliked';
import { getSleep } from '../plugins/sleepTimer';
import { getWebhookUrl } from '../plugins/webhook';
import { ytmHistoryPlugin } from '../plugins/ytmHistory';
import { autoplaySimilar } from '../utils/queue';
import { queueSplice, shiftedIndex } from '../utils/queueSync';
import type { PlayerState } from './usePlayerState';

interface NativePlanDeps {
  player: PlayerState;
  langRef: RefObject<Language>;
  pluginStates: Record<string, boolean>;
  crossfadeEnabled: boolean;
  automixOn: boolean;
  gaplessOn: boolean;
  discordClientId: string;
  radioRef: RefObject<RadioState | null>;
  radioLangRef: RefObject<Language>;
}

export function useNativePlan({
  player,
  langRef,
  pluginStates,
  crossfadeEnabled,
  automixOn,
  gaplessOn,
  discordClientId,
  radioRef,
  radioLangRef,
}: NativePlanDeps) {
  const {
    queue,
    queueIndex,
    playingFrom,
    trackSwitchingRef,
    playingFromIdRef,
    playingAlbumRef,
    loopMode,
    shuffleOn,
    isPlayingRef,
    queueRef,
    queueIndexRef,
  } = player;
  const isPlaying = player.playing.useValue();
  // Rust trzyma całą kolejkę i dostaje ją edycjami; wersja odrzuconej edycji wymusza wysłanie całości
  const sentQueueRef = useRef<{ tracks: Track[]; index: number; rev: number } | null>(null);
  const queueChainRef = useRef<Promise<void>>(Promise.resolve());
  const syncQueueRef = useLatest(() => {
    queueChainRef.current = queueChainRef.current.then(async () => {
      const tracks = queueRef.current;
      const index = Math.max(0, Math.min(queueIndexRef.current, tracks.length - 1));
      const sent = sentQueueRef.current;
      const diff = sent ? queueSplice(sent.tracks, tracks) : null;
      if (sent && !diff && sent.index === index) return;
      const full = (base: number) =>
        invoke<number>('zaudio_queue', { edit: { base, full: true, insert: tracks, index } });
      let rev: number;
      try {
        rev = sent
          ? await invoke<number>('zaudio_queue', {
              edit: {
                base: sent.rev,
                ...(diff ?? { start: 0, delete: 0, insert: [] }),
                index: index === shiftedIndex(sent.index, diff) ? null : index,
              },
            })
          : await full(0);
      } catch (cur) {
        if (typeof cur !== 'number') return;
        rev = await full(cur).catch(() => -1);
        if (rev < 0) return;
      }
      sentQueueRef.current = { tracks, index, rev };
    });
    return queueChainRef.current;
  });

  useEffect(() => {
    if (isNativeAudio()) void syncQueueRef.current();
  }, [queue, queueIndex, syncQueueRef]);

  const sendPlanRef = useLatest(() => {
    const sent = queue;
    const blockArtists = pluginManager.isEnabled('block-artists') ? readBlocked() : null;
    const skipAi = pluginManager.isEnabled('skip-ai-music');
    const skipBad = pluginManager.isEnabled('skip-disliked');
    return invoke('zaudio_plan', {
      plan: {
        drive: true,
        gapless:
          gaplessAlbums.get() &&
          (playingAlbumRef.current || !(crossfadeEnabled && pluginManager.isEnabled('crossfade'))),
        loopMode,
        shuffle: shuffleOn,
        crossfade:
          crossfadeEnabled && pluginManager.isEnabled('crossfade') ? getCrossfadeSeconds() : 0,
        automix: automix.get(),
        playingFrom,
        playingFromId: playingFromIdRef.current,
        discordClientId: pluginManager.isEnabled('discord-rpc') ? getDiscordClientId() : null,
        discordPaused: translations[currentLang()].discordPaused,
        mediaSession: pluginManager.isEnabled('media-session'),
        // bez okna radio na końcu kolejki dociąga Rust, tym samym strojeniem i z tymi samymi blokadami
        radio: autoplaySimilar.get() && {
          lang: radioLangRef.current,
          labels: ytmLabels(radioLangRef.current),
          tune: radioRef.current?.tuned
            ? (radioRef.current.chips[radioRef.current.active] ?? null)
            : null,
          blocked: blockArtists ?? [],
          hideExplicit:
            pluginManager.isEnabled('hide-explicit') || pluginManager.isEnabled('restricted-mode'),
        },
        // bez okna tekst dla telefonu z pilotem pobiera Rust, z tymi samymi źródłami co okno
        lyrics: pluginManager.isEnabled('remote-control')
          ? guestLyricsConfig(langRef.current)
          : null,
        plugins: {
          lastfm: pluginManager.isEnabled('lastfm-scrobbler'),
          listenbrainz: pluginManager.isEnabled('listenbrainz-scrobbler'),
          ytmHistory: pluginManager.isEnabled('ytm-history'),
          webhook: pluginManager.isEnabled('webhook') ? getWebhookUrl() || null : null,
          history: pluginManager.isEnabled('play-history'),
          sponsorblock: pluginManager.isEnabled('sponsorblock'),
          sleep: getSleep(),
          skip: sent
            .filter(
              (t) =>
                (blockArtists && isBlocked(t.artist, blockArtists)) ||
                (skipAi && isAiArtist(t.artistId)) ||
                (skipBad && isDisliked(t.id)) ||
                isHidden(t.id, playingFromIdRef.current)
            )
            .map((t) => t.id),
          handoff: (
            [lastfmPlugin, listenbrainzPlugin, ytmHistoryPlugin].find((p) =>
              pluginManager.isEnabled(p.id)
            ) ?? listenbrainzPlugin
          ).handoff(),
        },
        // okno usunięte w trakcie zmiany utworu: Rust musi wiedzieć, że ma grać dalej
        playing: isPlayingRef.current || trackSwitchingRef.current,
      },
    }).catch(() => undefined);
  });

  useEffect(() => {
    if (!isNativeAudio()) return;
    const handle = window.setTimeout(() => void sendPlanRef.current(), 150);
    return () => window.clearTimeout(handle);
  }, [
    queue,
    loopMode,
    shuffleOn,
    crossfadeEnabled,
    automixOn,
    gaplessOn,
    playingFrom,
    pluginStates,
    isPlaying,
    discordClientId,
    sendPlanRef,
  ]);

  useEffect(() => {
    if (!isNativeAudio()) return;
    const resend = () => void sendPlanRef.current();
    window.addEventListener(PLAN_CHANGED_EVENT, resend);
    return () => window.removeEventListener(PLAN_CHANGED_EVENT, resend);
  }, [sendPlanRef]);

  return { syncQueueRef, sendPlanRef };
}

export type NativePlan = ReturnType<typeof useNativePlan>;
