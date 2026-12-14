import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { listen } from '@tauri-apps/api/event';
import { LyricKaraokeText } from '../components/LyricKaraokeText';
import type { OverlayPayload } from './types';
import { getLyricsSyncOffset, overlaySettings } from '../plugins/lyricsOverlay';
import { useLyricsExtras, type LineExtras } from '../lyrics/extras';
import { PlainLyrics } from '../components/PlainLyrics';
import { headlessLyrics, listenHeadless } from '../utils/headlessFeed';
import { lyricsUnreachable, retryUnreachable } from '../lyrics/fetch';
import type { LyricsLine, LyricsResult } from '../api/youtube';
import { getActiveLyricIndex, lyricLineEnd, secondsUntilLyricChange } from '../lyrics/active';
import { lyricsLang } from '../lyrics/lang';
import { imgErr, imgLoaded, isYouTubeVideoId } from '../utils/covers';
import {
  auxEmit,
  closeThisWindow,
  currentWindowLabel,
  startWindowDrag,
  useAuxTexts,
} from '../utils/auxWindow';
import { attachOverlayWindowFit } from './windowFit';
import { slideEase } from '../utils/steppedEase';
import './overlay.css';
import '../reducedMotion.css';

const STORAGE_KEY = 'zenith_overlay_last';
const IS_SECOND_SCREEN = currentWindowLabel() === 'lyrics-second';

function OverlayChrome({ label }: { label: string }) {
  return (
    <div className="overlay-chrome" data-no-drag>
      <button
        type="button"
        className="overlay-close-btn"
        onClick={() => void closeThisWindow()}
        aria-label={label}
        title={label}
      >
        <svg
          width="14"
          height="14"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.6"
          strokeLinecap="round"
        >
          <path d="M6 6l12 12M18 6L6 18" />
        </svg>
      </button>
    </div>
  );
}

function lineScale(text: string): number {
  const len = text.length;
  if (len > 90) return 0.72;
  if (len > 60) return 0.82;
  if (len > 38) return 0.92;
  return 1;
}

function OverlayLines({
  synced,
  idx,
  getProgress,
  extras,
  playing,
}: {
  synced: LyricsLine[];
  idx: number;
  getProgress: () => number;
  extras?: LineExtras;
  playing: boolean;
}) {
  const cur = idx >= 0 ? synced[idx] : null;
  const end = lyricLineEnd(synced, idx);
  const prev = idx > 0 ? synced[idx - 1] : null;
  const next = synced[idx + 1] ?? null;
  const songLang = useMemo(() => lyricsLang(synced.map((l) => l.text).join('\n')), [synced]);
  return (
    <div className="ov-lines" key={idx} lang={songLang}>
      <div className="ov-line ov-line--side ov-line--prev" aria-hidden>
        {prev?.text || '\u00a0'}
      </div>
      <div
        className="ov-line ov-line--active"
        style={{ '--line-scale': lineScale(cur?.text ?? '') } as CSSProperties}
      >
        {cur?.text ? (
          <>
            <LyricKaraokeText
              text={cur.text}
              ruby={extras?.ruby}
              words={cur.words}
              active
              start={cur.time}
              end={end}
              getProgress={getProgress}
              playing={playing}
            />
            {extras?.roman && (
              <span className="ov-sub ov-sub--roman" lang={`${songLang}-Latn`}>
                <LyricKaraokeText
                  text={extras.roman}
                  words={cur.words}
                  wordsOf={cur.text.length}
                  active
                  start={cur.time}
                  end={end}
                  getProgress={getProgress}
                  playing={playing}
                />
              </span>
            )}
            {extras?.trans && (
              <span className="ov-sub ov-sub--trans" lang={document.documentElement.lang}>
                {extras.trans}
              </span>
            )}
          </>
        ) : (
          '\u266a'
        )}
      </div>
      <div className="ov-line ov-line--side ov-line--next" aria-hidden>
        {next?.text || '\u00a0'}
      </div>
    </div>
  );
}

function TrackMeta({ data }: { data: OverlayPayload }) {
  if (!data.title) return null;
  return (
    <div className="overlay-meta">
      {data.coverUrl && (
        <img
          src={data.coverUrl}
          alt=""
          className="overlay-cover"
          decoding="async"
          onLoad={imgLoaded}
          onError={imgErr}
          {...(isYouTubeVideoId(data.trackId) ? { 'data-video-id': data.trackId } : {})}
        />
      )}
      <div className="overlay-meta-text">
        <div className="overlay-track-title" title={data.title}>
          {data.title}
        </div>
        <div className="overlay-track-artist" title={data.artist}>
          {data.artist}
        </div>
      </div>
    </div>
  );
}

export default function OverlayApp() {
  const { lang, t } = useAuxTexts();
  const [data, setData] = useState<OverlayPayload | null>(null);
  const clockRef = useRef({ progress: 0, at: 0, seen: 0, playing: false, rate: 1 });
  const lyricsRef = useRef<Pick<
    OverlayPayload,
    'trackId' | 'synced' | 'text' | 'lyricsPending'
  > | null>(null);
  const [clockTick, setClockTick] = useState(0);
  const lastPersistKeyRef = useRef('');
  const [syncOffsetMs, setSyncOffsetMs] = useState(getLyricsSyncOffset);
  const fitCleanup = useRef<(() => void) | null>(null);
  const setPanelRef = useCallback((node: HTMLDivElement | null) => {
    fitCleanup.current?.();
    fitCleanup.current = null;
    if (node && !IS_SECOND_SCREEN) fitCleanup.current = attachOverlayWindowFit(node);
  }, []);
  useEffect(
    () => () => {
      fitCleanup.current?.();
      fitCleanup.current = null;
    },
    []
  );

  useEffect(() => {
    const onSync = () => setSyncOffsetMs(getLyricsSyncOffset());
    window.addEventListener('zenith-lyrics-sync-changed', onSync);
    return () => window.removeEventListener('zenith-lyrics-sync-changed', onSync);
  }, []);

  const ingest = useCallback((raw: OverlayPayload) => {
    if (IS_SECOND_SCREEN !== Boolean(raw.secondScreen)) return;
    if (!raw.lyricsSame) {
      lyricsRef.current = {
        trackId: raw.trackId,
        synced: raw.synced,
        text: raw.text,
        lyricsPending: raw.lyricsPending,
      };
    }
    // paczka bez tekstu przed pierwszą pełną (np. po przeładowaniu okna) nie ma z czym się skleić
    else if (!lyricsRef.current) return;
    const p: OverlayPayload = raw.lyricsSame ? { ...raw, ...lyricsRef.current } : raw;
    const c = clockRef.current;
    // paczka bez tempa (np. po zmianie ustawień) nie może cofnąć zegara do 1x
    const rate = p.rate && p.rate > 0 ? p.rate : c.rate;
    const at = performance.now();
    const restart = c.playing !== p.isPlaying || c.rate !== rate;
    // kotwica przy każdej paczce, bo IPC spóźnia się o kilka ms i każdy próg daje widoczny dryf
    clockRef.current = { progress: p.progress, at, seen: at, playing: p.isPlaying, rate };
    if (restart) setClockTick((n) => n + 1);
    setData((prev) => {
      if (!prev) return p;
      const sameTrack =
        prev.title === p.title &&
        prev.artist === p.artist &&
        prev.synced?.length === p.synced?.length &&
        prev.activeLyricIndex === p.activeLyricIndex &&
        prev.highContrast === p.highContrast &&
        prev.fontSize === p.fontSize &&
        prev.align === p.align &&
        prev.secondScreen === p.secondScreen &&
        prev.hideTrackMeta === p.hideTrackMeta &&
        prev.opacity === p.opacity &&
        prev.syncOffsetMs === p.syncOffsetMs &&
        prev.lyricsPending === p.lyricsPending &&
        (prev.text?.length ?? 0) === (p.text?.length ?? 0) &&
        prev.coverUrl === p.coverUrl;
      if (sameTrack && prev.isPlaying === p.isPlaying) return prev;
      if (sameTrack) return { ...prev, isPlaying: p.isPlaying, progress: p.progress };
      return p;
    });

    const persistKey = `${p.title}|${p.artist}|${p.synced?.length ?? 0}`;
    if (persistKey !== lastPersistKeyRef.current) {
      lastPersistKeyRef.current = persistKey;
      localStorage.setItem(
        STORAGE_KEY,
        JSON.stringify({
          title: p.title,
          artist: p.artist,
          coverUrl: p.coverUrl,
          trackId: p.trackId,
          syncedLen: p.synced?.length ?? 0,
          text: p.text ? '[plain]' : null,
        })
      );
    }
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let dead = false;
    // StrictMode sprząta efekt, zanim listen się rozwiąże; bez flagi pierwszy nasłuch zostałby na zawsze
    void listen<OverlayPayload>('zenith-lyrics-overlay', (e) => ingest(e.payload)).then((fn) => {
      if (dead) return fn();
      unlisten = fn;
      void auxEmit('zenith-overlay-ready', currentWindowLabel());
    });
    return () => {
      dead = true;
      unlisten?.();
    };
  }, [ingest]);

  useEffect(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    let asked = '';
    let last: OverlayPayload | null = null;
    let stopRetry: (() => void) | undefined;
    // bez okna głównego tekst pobieramy tu, a utwór i zegar przychodzą prosto z Rusta
    void listenHeadless((now) => {
      const tr = now.track;
      // powrót do utworu z wcześniejszego okresu bez okna musi pobrać tekst od nowa
      if (last?.trackId !== tr.id) {
        asked = '';
        stopRetry?.();
        stopRetry = undefined;
      }
      last = {
        title: tr.title,
        artist: tr.artist,
        trackId: tr.id,
        coverUrl: tr.coverLarge || tr.cover,
        progress: now.t,
        rate: now.rate,
        isPlaying: now.playing,
        ...overlaySettings(IS_SECOND_SCREEN, tr.id),
      };
      const known = lyricsRef.current?.trackId === tr.id;
      ingest(known ? { ...last, lyricsSame: true } : { ...last, lyricsPending: true });
      if (known || asked === tr.id) return;
      asked = tr.id;
      const take = (l: LyricsResult | null) => {
        if (!alive || last?.trackId !== tr.id) return false;
        ingest({ ...last, synced: l?.synced, text: l?.text ?? null });
        return true;
      };
      void headlessLyrics(now).then((l) => {
        if (take(l) && lyricsUnreachable(l)) {
          stopRetry = retryUnreachable(() => headlessLyrics(now), take);
        }
      });
    }).then((fn) => {
      if (alive) unlisten = fn;
      else fn();
    });
    return () => {
      alive = false;
      stopRetry?.();
      unlisten?.();
    };
  }, [ingest]);

  const [idx, setIdx] = useState(-1);
  const progressNowRef = useRef<() => number>(() => 0);
  const getOverlayProgress = useCallback(() => progressNowRef.current(), []);

  useEffect(() => {
    if (!data?.synced?.length) {
      setIdx(-1);
      progressNowRef.current = () => data?.progress ?? 0;
      return;
    }
    const offset = data.syncOffsetMs ?? syncOffsetMs;
    const now = () => {
      const c = clockRef.current;
      if (!c.playing) return c.progress;
      const elapsed = Math.min(performance.now(), c.seen + 12000) - c.at;
      return c.progress + (Math.max(0, elapsed) / 1000) * c.rate;
    };
    progressNowRef.current = () => now() + offset / 1000;
    const compute = () => getActiveLyricIndex(data.synced, now(), offset);
    setIdx(compute());
    if (!data.isPlaying) return;
    // budzimy się tuż przed następną linią zamiast w każdej klatce; nakładka jest zawsze widoczna i nie zwalnia
    let timer = 0;
    const loop = () => {
      const next = compute();
      setIdx((prev) => (prev === next ? prev : next));
      const rate = clockRef.current.rate > 0 ? clockRef.current.rate : 1;
      const wait = (secondsUntilLyricChange(data.synced, now(), next, offset) / rate) * 1000 - 40;
      timer = window.setTimeout(loop, Math.max(16, Math.min(wait, 250)));
    };
    loop();
    return () => window.clearTimeout(timer);
  }, [data, syncOffsetMs, clockTick]);

  const synced = data?.synced ?? [];
  const extras = useLyricsExtras(
    synced.map((l) => l.text),
    lang
  );

  if (!data || (!data.synced?.length && !data.text)) {
    return (
      <div
        className={`overlay-root size-md align-bottom${IS_SECOND_SCREEN ? ' second-screen' : ''}`}
        onMouseDown={startWindowDrag}
        title={t.auxDrag}
      >
        <div className="overlay-panel overlay-panel--idle" ref={setPanelRef}>
          <OverlayChrome label={t.winClose} />
          <div className="overlay-idle">
            {data?.title && !data.lyricsPending ? t.auxLyricsNone : t.auxLyricsIdle}
            <span className="overlay-idle-sub">
              {data?.title && !data.hideTrackMeta
                ? `${data.title} - ${data.artist}`
                : t.auxLyricsIdleHint}
            </span>
          </div>
        </div>
      </div>
    );
  }

  const rootClass = [
    'overlay-root',
    `size-${data.fontSize}`,
    `align-${data.align}`,
    data.highContrast ? 'high-contrast' : '',
    data.secondScreen ? 'second-screen' : '',
    data.hideTrackMeta ? 'lyrics-only' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <div
      className={rootClass}
      onMouseDown={startWindowDrag}
      style={
        {
          '--overlay-opacity': data.opacity,
          '--ov-ease': slideEase(520),
        } as CSSProperties
      }
    >
      <div className="overlay-panel" ref={setPanelRef}>
        <OverlayChrome label={t.winClose} />
        {!data.hideTrackMeta && <TrackMeta data={data} />}
        {synced.length > 0 ? (
          <div className="overlay-lyrics-stage">
            <OverlayLines
              synced={synced}
              idx={idx}
              getProgress={getOverlayProgress}
              extras={idx >= 0 ? extras[idx] : undefined}
              playing={data.isPlaying}
            />
          </div>
        ) : (
          <PlainLyrics text={data.text ?? ''} translateTo={lang} className="overlay-plain" />
        )}
      </div>
    </div>
  );
}
