import {
  StrictMode,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
} from 'react';
import { createRoot } from 'react-dom/client';
import { ErrorBoundary } from '../components/ErrorBoundary';
import { setupAppearance } from '../utils/appearance';
import { setupCustomCss } from '../utils/customCss';
import { reducedMotion } from '../utils/motion';
import { listen } from '@tauri-apps/api/event';
import {
  currentMonitor,
  getCurrentWindow,
  PhysicalPosition,
  PhysicalSize,
} from '@tauri-apps/api/window';
import { AppWindow, Heart, Image, MicVocal, Volume1, Volume2, VolumeX } from 'lucide-react';
import type { Track } from '../api/youtube';
import type { Strings } from '../i18n';
import { LyricKaraokeText } from '../components/LyricKaraokeText';
import { getActiveLyricIndex, lyricLineEnd, secondsUntilLyricChange } from '../lyrics/active';
import { useLyricsExtras } from '../lyrics/extras';
import { lyricsLang } from '../lyrics/lang';
import { lyricsUnreachable, retryUnreachable } from '../lyrics/fetch';
import type { LyricsResult } from '../api/youtube';
import type { LyricsLine } from '../api/ytm/types';
import type { OverlayPayload } from '../overlay/types';
import { getLyricsSyncOffset } from '../plugins/lyricsOverlay';
import {
  miniCard,
  miniHidden,
  miniLyrics,
  miniSize,
  miniSpot,
  type MiniPlayerPayload,
} from '../plugins/miniPlayer';
import {
  headlessLyrics,
  headlessToggleLike,
  isFavorite,
  listenHeadless,
  type HeadlessNow,
} from '../utils/headlessFeed';
import { imgErr, imgLoaded, isYouTubeVideoId } from '../utils/covers';
import { coverLedColor } from '../utils/coverTheme';
import { applyWheelVolume } from '../utils/dom';
import { formatTime } from '../utils/playback';
import {
  auxEmit,
  closeThisWindow,
  loadAuxTexts,
  markOpaqueAuxWindow,
  startWindowDrag,
  useAuxTexts,
} from '../utils/auxWindow';
import './mini.css';
import '../reducedMotion.css';

type Clock = { progress: number; at: number; playing: boolean; rate: number };

const FRAME_MS = 1000 / 60;
const easeOut = (t: number) => 1 - (1 - t) ** 5;
type Pose = { y: number; s: number; o: number };

// przejście linii liczy się co ~16 ms, nie w każdej klatce monitora: na 200 Hz to ponad 3 razy mniej rysowania
function glide(el: Element | null, from: Pose, to: Pose, ms: number, fill: FillMode, delay = 0) {
  if (!el || typeof el.animate !== 'function') return;
  // przy ograniczonym ruchu stan końcowy od razu, a fill dalej go trzyma, gdy ma trzymać
  if (reducedMotion()) [ms, delay] = [0, 0];
  const n = Math.max(1, Math.round(ms / FRAME_MS));
  const at = (a: number, b: number, e: number) => a + (b - a) * e;
  const frames = Array.from({ length: n + 1 }, (_, k) => {
    const e = easeOut(k / n);
    return {
      transform: `translate3d(0, ${at(from.y, to.y, e)}px, 0) scale(${at(from.s, to.s, e)})`,
      opacity: at(from.o, to.o, e),
    };
  });
  el.animate(frames, { duration: ms, delay, easing: `steps(${n}, jump-end)`, fill });
}

const clockNow = (c: Clock) =>
  c.playing ? c.progress + (Math.max(0, performance.now() - c.at) / 1000) * c.rate : c.progress;
type MiniLyricsState = {
  trackId?: string;
  synced?: LyricsLine[];
  text?: string | null;
  syncOffsetMs?: number;
  pending?: boolean;
  unreachable?: boolean;
};

type Place = { pos: { x: number; y: number }; size: { width: number; height: number } };
// okno odsunięte od krawędzi po powiększeniu wraca po zmniejszeniu dokładnie tam, gdzie stało
let parked: { from: Place; at: Place['pos'] } | null = null;

async function fitOnScreen(width: number, height: number, resized: boolean) {
  const win = getCurrentWindow();
  const old = await win.outerSize();
  // skala strony obejmuje też powiększenie tekstu w systemie, którego skala okna nie zna
  const dpr = window.devicePixelRatio;
  await win.setSize(new PhysicalSize(Math.round(width * dpr), Math.round(height * dpr)));
  const [mon, pos, size] = await Promise.all([
    currentMonitor(),
    win.outerPosition(),
    win.outerSize(),
  ]);
  if (!mon) return;
  const { position, size: work } = mon.workArea;
  const area = { x: position.x, y: position.y, width: work.width, height: work.height };
  const still = parked?.at.x === pos.x && parked.at.y === pos.y;
  // świeże okno ma rozmiar z Rusta, a nie z poprzedniego układu, więc nie ma którego boku trzymać
  const from = still && parked ? parked.from : { pos, size: resized ? old : size };
  const at = miniSpot(from.pos, from.size, size, area);
  parked = { from, at };
  if (at.x !== pos.x || at.y !== pos.y) await win.setPosition(new PhysicalPosition(at.x, at.y));
}

const act = (action: string) => void auxEmit('zenith-mini-action', action);

function CloseButton({ label }: { label: string }) {
  return (
    <button
      type="button"
      className="mini-chip"
      onClick={() => void closeThisWindow()}
      aria-label={label}
      title={label}
    >
      <svg
        width="10"
        height="10"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="3"
        strokeLinecap="round"
      >
        <path d="M6 6l12 12M18 6L6 18" />
      </svg>
    </button>
  );
}

function Volume({
  value,
  t,
  onMute,
  onChange,
}: {
  value: number;
  t: Strings;
  onMute: () => void;
  onChange: (v: number) => void;
}) {
  const Icon = value === 0 ? VolumeX : value < 0.5 ? Volume1 : Volume2;
  const label = value === 0 ? t.unmute : t.mute;
  const pct = `${Math.round(value * 100)}%`;
  return (
    <div className="mini-volume">
      <button type="button" className="mini-mute" onClick={onMute} aria-label={label} title={label}>
        <Icon size={15} />
      </button>
      <input
        type="range"
        min={0}
        max={1}
        step={0.01}
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
        aria-label={t.volume}
        aria-valuetext={pct}
        title={pct}
        style={{ '--v': pct } as CSSProperties}
      />
    </div>
  );
}

function SeekBar({
  data,
  clock,
  label,
  onSeek,
}: {
  data: MiniPlayerPayload;
  clock: Clock;
  label: string;
  onSeek: (t: number) => void;
}) {
  const fillRef = useRef<HTMLDivElement>(null);
  const runRef = useRef<Animation | null>(null);
  const [drag, setDrag] = useState<number | null>(null);
  const [hover, setHover] = useState<number | null>(null);
  const d = data.duration;

  useEffect(() => {
    const el = fillRef.current;
    runRef.current?.cancel();
    runRef.current = null;
    if (!el) return;
    if (drag !== null) {
      el.style.transform = `scaleX(${drag})`;
      return;
    }
    const t = clockNow(clock);
    const p0 = d > 0 ? Math.max(0, Math.min(1, t / d)) : 0;
    el.style.transform = `scaleX(${p0})`;
    if (!clock.playing || d <= 0 || p0 >= 1) return;
    // pasek przesuwa się co pełny piksel, więc kompozytor rysuje raz na sekundę lub rzadziej zamiast 60 razy
    const px = (el.parentElement?.offsetWidth ?? 0) * devicePixelRatio * (1 - p0);
    runRef.current = el.animate([{ transform: `scaleX(${p0})` }, { transform: 'scaleX(1)' }], {
      duration: ((d - t) / clock.rate) * 1000,
      easing: `steps(${Math.max(1, Math.round(px))}, jump-end)`,
      fill: 'forwards',
    });
  }, [clock, d, drag]);

  const frac = (e: ReactPointerEvent<HTMLDivElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    return r.width > 0 ? Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)) : 0;
  };

  const seekable = d > 0;
  const shown = drag ?? hover;
  const now = Math.min(d, Math.max(0, data.progress));

  return (
    <div
      className={`mini-seek${drag !== null ? ' is-dragging' : ''}${seekable ? '' : ' is-locked'}`}
      data-no-drag
      role="slider"
      tabIndex={seekable ? 0 : -1}
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={Math.round(d)}
      aria-valuenow={Math.round(now)}
      aria-valuetext={`${formatTime(now)} / ${formatTime(d)}`}
      onPointerDown={(e) => {
        if (!seekable || e.button !== 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        setDrag(frac(e));
      }}
      onPointerMove={(e) => {
        if (!seekable) return;
        const f = frac(e);
        setHover(f);
        if (drag !== null) setDrag(f);
      }}
      onPointerUp={(e) => {
        if (drag === null) return;
        onSeek(frac(e) * d);
        setDrag(null);
      }}
      onPointerCancel={() => setDrag(null)}
      onPointerLeave={() => setHover(null)}
      onKeyDown={(e: ReactKeyboardEvent) => {
        if (!seekable) return;
        const step = e.key === 'ArrowRight' ? 5 : e.key === 'ArrowLeft' ? -5 : 0;
        if (!step) return;
        e.preventDefault();
        onSeek(Math.max(0, Math.min(d - 0.5, now + step)));
      }}
    >
      <div className="mini-progress">
        <div className="mini-progress-fill" ref={fillRef} />
      </div>
      {shown !== null && seekable && (
        <>
          <span className="mini-seek-thumb" style={{ left: `${shown * 100}%` }} />
          <span
            className="mini-seek-time"
            style={{ left: `clamp(16px, ${shown * 100}%, calc(100% - 16px))` }}
          >
            {formatTime(shown * d)}
          </span>
        </>
      )}
    </div>
  );
}

function MiniLyrics({
  lyr,
  clockRef,
  clock,
  playing,
  t,
  lang,
}: {
  lyr: MiniLyricsState | null;
  clockRef: { current: Clock };
  clock: Clock;
  playing: boolean;
  t: Strings;
  lang: string;
}) {
  const lines = lyr?.synced;
  const offsetMs = lyr?.syncOffsetMs ?? 0;
  const extras = useLyricsExtras(lines?.map((l) => l.text) ?? [], lang);
  const songLang = useMemo(() => lyricsLang(lines?.map((l) => l.text).join('\n') ?? ''), [lines]);
  // prev to linia, która właśnie schodzi; jej wyjście i wejście następnej to jedno płynne przejście
  const [{ idx, prev, moved }, setPos] = useState({ idx: -1, prev: -1, moved: false });
  const now = useCallback(() => clockNow(clockRef.current), [clockRef]);
  const boxRef = useRef<HTMLDivElement>(null);

  // stara linia wyjeżdża w górę, nowa rośnie z miejsca szarej następnej (12/15 = 0,8), obie o 22 px naraz
  useLayoutEffect(() => {
    const box = boxRef.current;
    if (!moved || !box) return;
    const page = box.querySelector('.mini-lyrics-page.is-entering');
    const out = box.querySelector('.mini-lyrics-page.is-leaving');
    glide(out, { y: 0, s: 1, o: 1 }, { y: -22, s: 1, o: 0 }, 440, 'forwards');
    const cur = page?.querySelector('.mini-lyric.is-active') ?? null;
    glide(cur, { y: 22, s: 0.8, o: 0.4 }, { y: 0, s: 1, o: 1 }, 440, 'backwards');
    page?.querySelectorAll('.mini-lyric.is-next, .mini-lyric.is-sub').forEach((el) => {
      glide(el, { y: 10, s: 1, o: 0 }, { y: 0, s: 1, o: 1 }, 440, 'backwards', 60);
    });
  }, [idx, moved]);
  const getProgress = useCallback(() => now() + offsetMs / 1000, [now, offsetMs]);

  useEffect(() => {
    if (!lines?.length) {
      setPos({ idx: -1, prev: -1, moved: false });
      return;
    }
    const compute = () => getActiveLyricIndex(lines, now(), offsetMs);
    const first = compute();
    setPos((p) => (p.idx === first ? p : { idx: first, prev: -1, moved: false }));
    if (!playing) return;
    // budzimy się tylko tuż przed następną linią; przewinięcie zmienia zegar i uruchamia efekt od nowa
    let timer = 0;
    const loop = () => {
      const next = compute();
      setPos((p) => (p.idx === next ? p : { idx: next, prev: p.idx, moved: true }));
      const rate = clockRef.current.rate > 0 ? clockRef.current.rate : 1;
      const wait = (secondsUntilLyricChange(lines, now(), next, offsetMs) / rate) * 1000 - 40;
      if (Number.isFinite(wait)) timer = window.setTimeout(loop, Math.max(16, wait));
    };
    loop();
    return () => window.clearTimeout(timer);
  }, [lines, offsetMs, playing, now, clockRef, clock]);

  if (!lines?.length) {
    const label = lyr?.pending
      ? t.auxLyricsLoading
      : lyr?.text
        ? t.auxLyricsUnsynced
        : t.auxLyricsNone;
    return (
      <div className="mini-lyrics is-empty">
        <span>{label}</span>
      </div>
    );
  }
  const cur = idx >= 0 ? lines[idx] : null;
  const next = lines[idx + 1] ?? null;
  const end = lyricLineEnd(lines, idx);
  const { roman, trans } = (idx >= 0 && extras[idx]) || {};
  const gone = prev >= 0 && prev !== idx ? lines[prev] : null;
  return (
    <div className={`mini-lyrics${roman || trans ? ' has-extras' : ''}`} ref={boxRef}>
      {gone?.text && (
        <div className="mini-lyrics-page is-leaving" key={`out-${prev}-${idx}`} aria-hidden>
          <div className="mini-lyric is-active">{gone.text}</div>
          <div className="mini-lyric is-next is-ghost">{lines[prev + 1]?.text || ' '}</div>
        </div>
      )}
      <div className={`mini-lyrics-page${moved ? ' is-entering' : ''}`} key={idx} lang={songLang}>
        <div className="mini-lyric is-active">
          {cur?.text ? (
            <LyricKaraokeText
              text={cur.text}
              words={cur.words}
              active
              start={cur.time}
              end={end}
              getProgress={getProgress}
              playing={playing}
            />
          ) : (
            '♪'
          )}
        </div>
        {cur && roman && (
          <div className="mini-lyric is-sub is-roman" lang={`${songLang}-Latn`}>
            <LyricKaraokeText
              text={roman}
              words={cur.words}
              wordsOf={cur.text.length}
              active
              start={cur.time}
              end={end}
              getProgress={getProgress}
              playing={playing}
            />
          </div>
        )}
        {cur && trans && (
          <div className="mini-lyric is-sub is-trans" lang={lang}>
            {trans}
          </div>
        )}
        {!(roman && trans) && (
          <div className="mini-lyric is-next" aria-hidden>
            {next?.text || ' '}
          </div>
        )}
      </div>
    </div>
  );
}

function MiniApp() {
  const { lang, t } = useAuxTexts();
  const [data, setData] = useState<MiniPlayerPayload | null>(null);
  const [lyr, setLyr] = useState<MiniLyricsState | null>(null);
  const lyrRef = useRef(lyr);
  lyrRef.current = lyr;
  // bez okna głównego utwór przychodzi z Rusta, a tekst i polubienie obsługuje samo mini okno
  const [headNow, setHeadNow] = useState<HeadlessNow | null>(null);
  const headTrackRef = useRef<Track | null>(null);
  const showLyrics = miniLyrics.useValue();
  const card = miniCard.useValue();
  const hide = {
    play: miniHidden.play.useValue(),
    seek: miniHidden.seek.useValue(),
    like: miniHidden.like.useValue(),
    prev: miniHidden.prev.useValue(),
    next: miniHidden.next.useValue(),
    volume: miniHidden.volume.useValue(),
  };
  const volumeRef = useRef(1);
  const volumeAtRef = useRef(-Infinity);
  const clockRef = useRef<Clock>({ progress: 0, at: 0, playing: false, rate: 1 });

  const anchor = (progress: number, playing: boolean, rate?: number) => {
    const c = clockRef.current;
    // paczka bez tempa (część wysyłek go nie podaje) zostawia ostatnie znane zamiast cofać do 1x
    const r = rate && rate > 0 ? rate : c.rate;
    // drgania znacznika z ticków (do 150 ms) nie przestawiają animacji, bo każde przestawienie szarpie wypełnieniem
    if (playing && c.playing && c.rate === r && Math.abs(clockNow(c) - progress) < 0.15) return;
    clockRef.current = { progress, at: performance.now(), playing, rate: r };
  };

  // echo z głównego okna spóźnia się za suwakiem i kółkiem, więc tuż po własnej zmianie cofałoby głośność
  const heardVolume = (v?: number) => {
    if (v !== undefined && performance.now() - volumeAtRef.current > 600) volumeRef.current = v;
    return volumeRef.current;
  };
  const changeVolume = (v: number) => {
    if (v === volumeRef.current) return;
    volumeRef.current = v;
    volumeAtRef.current = performance.now();
    act(`volume:${v.toFixed(3)}`);
    setData((prev) => prev && { ...prev, volume: v });
  };
  const toggleMute = () => {
    volumeAtRef.current = -Infinity;
    act('mute');
  };

  useEffect(() => {
    const stateReady = listen<MiniPlayerPayload>('zenith-mini-state', (e) => {
      headTrackRef.current = null;
      setHeadNow(null);
      anchor(e.payload.progress, e.payload.isPlaying, e.payload.rate);
      setData({ ...e.payload, volume: heardVolume(e.payload.volume) });
    });
    const lyricsReady = listen<OverlayPayload>('zenith-mini-lyrics', (e) => {
      const p = e.payload;
      anchor(p.progress, p.isPlaying, p.rate);
      // paczka z lyricsSame ma tylko zegar, tekst zostaje z poprzedniej
      setLyr((prev) =>
        p.lyricsSame
          ? prev && { ...prev, syncOffsetMs: p.syncOffsetMs }
          : { trackId: p.trackId, synced: p.synced, text: p.text, syncOffsetMs: p.syncOffsetMs }
      );
    });
    // pełny tekst przychodzi raz po „ready”; wysłany przed podpięciem nasłuchu tekstu ginie
    void Promise.all([stateReady, lyricsReady]).then(() => auxEmit('zenith-mini-ready'));
    const headReady = listenHeadless((now) => {
      const tr = now.track;
      headTrackRef.current = tr;
      anchor(now.t, now.playing, now.rate);
      setData((prev) => ({
        title: tr.title,
        artist: tr.artist,
        trackId: tr.id,
        coverUrl: tr.coverSmall || tr.cover,
        coverLarge: tr.coverLarge || tr.cover,
        progress: now.t,
        duration: now.d ?? tr.durationSec ?? 0,
        isPlaying: now.playing,
        rate: now.rate,
        liked: prev?.trackId === tr.id ? prev.liked : isFavorite(tr.id),
        volume: heardVolume(now.volume),
      }));
      setHeadNow((prev) => (prev?.track.id === tr.id ? prev : now));
    });
    return () => {
      // odpinamy po podpięciu: sprzątanie przed rozwiązaniem listen (StrictMode) zostawiłoby podwójny nasłuch
      for (const ready of [stateReady, lyricsReady, headReady]) void ready.then((off) => off());
    };
  }, []);

  useEffect(() => {
    if (!headNow || !showLyrics) return;
    const id = headNow.track.id;
    if (lyrRef.current?.trackId === id && !lyrRef.current.unreachable) return;
    let alive = true;
    let stop: (() => void) | undefined;
    const show = (l: LyricsResult | null) =>
      alive &&
      setLyr({
        trackId: id,
        synced: l?.synced,
        text: l?.text,
        syncOffsetMs: getLyricsSyncOffset(id),
        unreachable: lyricsUnreachable(l),
      });
    setLyr({ trackId: id, pending: true });
    void headlessLyrics(headNow).then((l) => {
      if (!alive) return;
      show(l);
      if (lyricsUnreachable(l)) stop = retryUnreachable(() => headlessLyrics(headNow), show);
    });
    return () => {
      alive = false;
      stop?.();
      // przerwane pobieranie nie może zostawić wiecznego wczytywania
      setLyr((prev) => (prev?.pending && prev.trackId === id ? null : prev));
    };
  }, [headNow, showLyrics]);

  const { w: wantW, h: wantH } = miniSize({
    play: !hide.play,
    seek: !hide.seek,
    prev: !hide.prev,
    next: !hide.next,
    volume: !hide.volume,
    lyrics: showLyrics,
    card,
  });
  const fittedRef = useRef(false);
  useEffect(() => {
    const fit = (resized = false) => {
      if (Math.abs(window.innerWidth - wantW) < 2 && Math.abs(window.innerHeight - wantH) < 2)
        return;
      void fitOnScreen(wantW, wantH, resized).catch(() => undefined);
    };
    fit(fittedRef.current);
    fittedRef.current = true;
    // rozmiaru nie zmienia użytkownik, więc inny niż liczony to skutek przejścia na monitor o innej skali
    let timer = 0;
    const onResize = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(fit, 300);
    };
    window.addEventListener('resize', onResize);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener('resize', onResize);
    };
  }, [wantW, wantH]);

  const [grad, setGrad] = useState<[string, string] | null>(null);
  const coverUrl = data?.coverUrl;
  useEffect(() => {
    if (!coverUrl) return setGrad(null);
    let alive = true;
    void coverLedColor(coverUrl).then((c) => {
      if (!alive) return;
      if (!c) return setGrad(null);
      // drugi przystanek rozjaśniony w stronę bieli, jak w domyślnym przejściu z fioletu do bieli
      const lift = (v: number) => Math.round(v + (255 - v) * 0.6);
      setGrad([`rgb(${c.join(', ')})`, `rgb(${c.map(lift).join(', ')})`]);
    });
    return () => {
      alive = false;
    };
  }, [coverUrl]);

  const seek = useCallback((t: number) => {
    act(`seek:${t.toFixed(2)}`);
    // pasek od razu stoi tam, gdzie puszczono, zanim główne okno odeśle nową pozycję
    setData((prev) => {
      if (!prev) return prev;
      anchor(t, prev.isPlaying, prev.rate);
      return { ...prev, progress: t };
    });
  }, []);

  const chips = (
    <div className="mini-chips">
      <button
        type="button"
        className={`mini-chip${showLyrics ? ' on' : ''}`}
        onClick={() => miniLyrics.set(!showLyrics)}
        aria-pressed={showLyrics}
        aria-label={showLyrics ? t.auxLyricsHide : t.auxLyricsShow}
        title={showLyrics ? t.auxLyricsHide : t.auxLyricsShow}
      >
        <MicVocal size={11} strokeWidth={2.6} />
      </button>
      <button
        type="button"
        className={`mini-chip${card ? ' on' : ''}`}
        onClick={() => miniCard.set(!card)}
        aria-pressed={card}
        aria-label={t.miniCard}
        title={t.miniCard}
      >
        <Image size={11} strokeWidth={2.6} />
      </button>
      <button
        type="button"
        className="mini-chip"
        onClick={() => act('open-main')}
        aria-label={t.trayShow}
        title={t.trayShow}
      >
        <AppWindow size={11} strokeWidth={2.6} />
      </button>
      <CloseButton label={t.winClose} />
    </div>
  );

  if (!data?.title) {
    return (
      <main
        className={`mini-root${card ? ' is-card' : ''}`}
        onMouseDown={startWindowDrag}
        title={t.auxDrag}
      >
        <span className="mini-idle">{t.nothingPlaying}</span>
        {chips}
      </main>
    );
  }

  return (
    <main
      className={`mini-root${card ? ' is-card' : ''}${showLyrics ? ' has-lyrics' : ''}`}
      style={grad ? ({ '--mini-c1': grad[0], '--mini-c2': grad[1] } as CSSProperties) : undefined}
      onMouseDown={startWindowDrag}
      onWheel={(e) => {
        if (!hide.volume) changeVolume(applyWheelVolume(volumeRef.current, e));
      }}
    >
      {chips}
      <div className="mini-main">
        {data.coverUrl && (
          <img
            src={(card && data.coverLarge) || data.coverUrl}
            alt=""
            className="mini-cover"
            onLoad={imgLoaded}
            onError={imgErr}
            {...(isYouTubeVideoId(data.trackId) ? { 'data-video-id': data.trackId } : {})}
          />
        )}
        <div className="mini-info">
          <div className="mini-title-row">
            <div className="mini-title" title={data.title}>
              {data.title}
            </div>
            {!hide.like && isYouTubeVideoId(data.trackId) && (
              <button
                type="button"
                className={`mini-like${data.liked ? ' on' : ''}`}
                onClick={() => {
                  const want = !data.liked;
                  setData((prev) => prev && { ...prev, liked: want });
                  const tr = headTrackRef.current;
                  if (!tr) return act('like');
                  void headlessToggleLike(tr, want).then(
                    (liked) =>
                      setData((prev) => (prev?.trackId === tr.id ? { ...prev, liked } : prev)),
                    () =>
                      setData((prev) =>
                        prev?.trackId === tr.id ? { ...prev, liked: !want } : prev
                      )
                  );
                }}
                aria-pressed={Boolean(data.liked)}
                aria-label={t.favs}
                title={t.favs}
              >
                <Heart size={13} strokeWidth={2.4} fill={data.liked ? 'currentColor' : 'none'} />
              </button>
            )}
          </div>
          <div className="mini-artist">{data.artist}</div>
        </div>
        {!(hide.prev && hide.play && hide.next) && (
          <div className="mini-controls">
            {!hide.prev && (
              <button
                className="mini-btn"
                onClick={() => act('prev')}
                aria-label={t.previousTrack}
                title={t.previousTrack}
              >
                <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor">
                  <path d="M6 6h2v12H6zm3.5 6 8.5 6V6z" />
                </svg>
              </button>
            )}
            {!hide.play && (
              <button
                className="mini-btn play"
                onClick={() => act('toggle-play')}
                aria-label={data.isPlaying ? t.pause : t.play}
                title={data.isPlaying ? t.pause : t.play}
              >
                {data.isPlaying ? (
                  <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor">
                    <path d="M6 5h4v14H6zm8 0h4v14h-4z" />
                  </svg>
                ) : (
                  <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor">
                    <path d="M8 5v14l11-7z" />
                  </svg>
                )}
              </button>
            )}
            {!hide.next && (
              <button
                className="mini-btn"
                onClick={() => act('next')}
                aria-label={t.nextTrack}
                title={t.nextTrack}
              >
                <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor">
                  <path d="M6 18l8.5-6L6 6v12zM16 6v12h2V6h-2z" />
                </svg>
              </button>
            )}
          </div>
        )}
        {!(hide.seek && hide.volume) && (
          <div className="mini-rail">
            {!hide.seek && (
              <SeekBar data={data} clock={clockRef.current} label={t.seekLabel} onSeek={seek} />
            )}
            {!hide.volume && (
              <Volume value={data.volume ?? 1} t={t} onMute={toggleMute} onChange={changeVolume} />
            )}
          </div>
        )}
      </div>
      {showLyrics && (
        <MiniLyrics
          lyr={lyr?.trackId && lyr.trackId !== data.trackId ? null : lyr}
          clockRef={clockRef}
          clock={clockRef.current}
          playing={data.isPlaying}
          t={t}
          lang={lang}
        />
      )}
    </main>
  );
}

markOpaqueAuxWindow();
setupAppearance();
setupCustomCss();
void loadAuxTexts().then(() =>
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <ErrorBoundary>
        <MiniApp />
      </ErrorBoundary>
    </StrictMode>
  )
);
