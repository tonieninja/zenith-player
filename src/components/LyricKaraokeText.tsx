import { memo, useEffect, useRef, useState } from 'react';
import { useLightLyrics } from '../lyrics/light';
import type { Ruby } from '../lyrics/romanize';
import { RubyText } from './RubyText';

// wymazywanie skacze 30 razy na sekundę: przy miękkiej krawędzi wygląda płynnie, a WebView2 nie rysuje 60 klatek
const WIPE_FRAME_MS = 1000 / 30;
const wipeEasing = (ms: number) =>
  `steps(${Math.max(1, Math.round(ms / WIPE_FRAME_MS))}, jump-end)`;

// `at` to miejsce wiersza na wspólnej osi: piksele tekstu we wszystkich wierszach ekranu przed nim
type Row = { x: number; w: number; y0: number; y1: number; at: number };
/** [sekunda od początku linii, ile już wypełnione]. */
export type Mark = [number, number];

function measureRows(fill: HTMLElement): Row[] {
  const W = fill.offsetWidth;
  const H = fill.offsetHeight;
  if (W <= 0 || H <= 0) return [];
  const box = fill.getBoundingClientRect();
  const sx = box.width / W || 1;
  const sy = box.height / H || 1;
  const raw: { x0: number; x1: number; y0: number; y1: number }[] = [];
  const readings = Array.from(fill.querySelectorAll('rt'), (el) => el.getBoundingClientRect());
  const range = document.createRange();
  range.selectNodeContents(fill);
  for (const r of Array.from(range.getClientRects())) {
    if (r.width < 0.5 || r.height < 0.5) continue;
    if (readings.some((q) => r.top >= q.top - 1 && r.bottom <= q.bottom + 1)) continue;
    const x0 = (r.left - box.left) / sx;
    const x1 = (r.right - box.left) / sx;
    const y0 = (r.top - box.top) / sy;
    const y1 = (r.bottom - box.top) / sy;
    const same = raw.find((q) => Math.abs((q.y0 + q.y1) / 2 - (y0 + y1) / 2) < (y1 - y0) / 2);
    if (same) {
      same.x0 = Math.min(same.x0, x0);
      same.x1 = Math.max(same.x1, x1);
      same.y0 = Math.min(same.y0, y0);
      same.y1 = Math.max(same.y1, y1);
    } else raw.push({ x0, x1, y0, y1 });
  }
  range.detach?.();
  if (!raw.length) raw.push({ x0: 0, x1: W, y0: 0, y1: H });
  raw.sort((p, q) => p.y0 - q.y0);
  // czytanie nad kanji należy do wiersza pod nim, inaczej wypełniałoby się jako osobny wiersz
  for (const q of readings) {
    const row = raw.find((r) => r.y1 > (q.bottom - box.top) / sy);
    if (row) row.y0 = Math.min(row.y0, (q.top - box.top) / sy);
  }
  const pad = Math.max(8, Math.round(parseFloat(getComputedStyle(fill).fontSize || '16') * 0.6));
  let at = 0;
  return raw.map((r, i) => {
    const prev = raw[i - 1];
    const next = raw[i + 1];
    const y0 = prev ? (prev.y1 + r.y0) / 2 : Math.min(0, r.y0) - pad;
    const y1 = next ? (r.y1 + next.y0) / 2 : Math.max(H, r.y1) + pad;
    const row = {
      x: Math.floor(r.x0),
      w: Math.ceil(r.x1 - r.x0),
      y0: Math.floor(y0),
      y1: Math.ceil(y1),
      at,
    };
    at += row.w;
    return row;
  });
}

const rowsEnd = (rows: Row[]) => rows[rows.length - 1]!.at + rows[rows.length - 1]!.w;

/** Zamienia liczby znaków na piksele osi wierszy, po prawej krawędzi ostatniego zaśpiewanego znaku. */
function wordMarks(fill: HTMLElement, rows: Row[], words: Mark[], span: number): Mark[] {
  const box = fill.getBoundingClientRect();
  const sx = box.width / fill.offsetWidth || 1;
  const sy = box.height / fill.offsetHeight || 1;
  const texts: Text[] = [];
  const walker = document.createTreeWalker(fill, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    const node = walker.currentNode as Text;
    if (!node.parentElement?.closest('rt')) texts.push(node);
  }
  const range = document.createRange();
  const pixels = (chars: number): number => {
    let left = chars;
    for (const node of texts) {
      if (left > node.length) {
        left -= node.length;
        continue;
      }
      if (left < 1) return 0;
      range.setStart(node, left - 1);
      range.setEnd(node, left);
      const r = range.getBoundingClientRect();
      const y = ((r.top + r.bottom) / 2 - box.top) / sy;
      const row = rows.find((q) => y <= q.y1) ?? rows[rows.length - 1]!;
      return row.at + Math.min(row.w, Math.max(0, (r.right - box.left) / sx - row.x));
    }
    return rowsEnd(rows);
  };
  return words.map(([t, chars]): Mark => [Math.min(span, t), pixels(chars)]);
}

/** Klatki jednego wiersza ekranu: kiedy (0–1 całej linii) i jaka jego część jest wypełniona. */
export function rowFrames(marks: Mark[], span: number, at: number, width: number): Mark[] {
  const out: Mark[] = [];
  const add = (t: number, px: number) =>
    out.push([Math.min(1, Math.max(0, t / span)), Math.min(1, Math.max(0, (px - at) / width))]);
  let [t0, p0]: Mark = [0, 0];
  for (const [t, p] of marks) {
    // wejście w wiersz i wyjście z niego wypadają w środku słowa tylko wtedy, gdy to słowo się łamie
    for (const edge of [at, at + width])
      if (p0 < edge && edge < p) add(t0 + ((edge - p0) / (p - p0)) * (t - t0), edge);
    add(t, p);
    [t0, p0] = [t, p];
  }
  return out;
}

function watchLayout(fill: HTMLElement, rebuild: () => void): () => void {
  let key = `${fill.offsetWidth}x${fill.offsetHeight}`;
  const ro =
    typeof ResizeObserver === 'function'
      ? new ResizeObserver(() => {
          const k = `${fill.offsetWidth}x${fill.offsetHeight}`;
          if (k === key) return;
          key = k;
          rebuild();
        })
      : null;
  ro?.observe(fill);
  let alive = true;
  if (document.fonts && document.fonts.status !== 'loaded') {
    void document.fonts.ready.then(() => alive && rebuild());
  }
  return () => {
    alive = false;
    ro?.disconnect();
  };
}

// tempo z poprzedniej linii: nowa nie startuje w 1x, więc nie odskakuje przez pierwsze pół sekundy
let knownRate = 1;

function driveWipe(
  getAnims: () => Animation[],
  span: number,
  pos: () => number,
  setPlaying: (p: boolean) => void,
  live: boolean
): () => void {
  const clamp = (v: number) => Math.max(0, Math.min(span, v)) * 1000;
  const setAll = (ms: number) => getAnims().forEach((a) => (a.currentTime = ms));
  let playing = true;
  const setP = (p: boolean) => {
    playing = p;
    setPlaying(p);
  };
  let last = pos();
  let lastAt = performance.now();
  let seenRate = knownRate;
  if (knownRate !== 1) getAnims().forEach((a) => a.updatePlaybackRate(knownRate));
  setP(last >= 0 && last < span);
  setAll(clamp(last));
  if (!playing) getAnims().forEach((a) => a.pause());
  let stalls = 0;
  let heldAt = Number.NaN;
  const sync = () => {
    const now = pos();
    const at = performance.now();
    // tempo odtwarzania z dwóch odczytów zegara, zaokrąglone do 0,05, żeby szum go nie przestawiał
    const rate = Math.round(((now - last) / Math.max(1, at - lastAt)) * 20000) / 20;
    lastAt = at;
    stalls = now === last ? stalls + 1 : 0;
    const advancing = stalls < 1;
    last = now;
    const want = clamp(now);
    if (!getAnims().length) return;
    if (!advancing || now < 0 || now >= span) {
      if (playing) {
        setP(false);
        getAnims().forEach((a) => a.pause());
        setAll(want);
        heldAt = want;
      } else if (want !== heldAt) {
        setAll(want);
        heldAt = want;
      }
    } else if (!playing) {
      setP(true);
      heldAt = Number.NaN;
      getAnims().forEach((a) => a.play());
      setAll(want);
    } else {
      const all = getAnims();
      const ref = all[all.length - 1];
      // dwa zgodne odczyty, bo pojedynczy skok (przewinięcie) wyglądałby jak tempo 3x
      if (rate === seenRate && rate >= 0.25 && rate <= 4 && ref.playbackRate !== rate) {
        knownRate = rate;
        all.forEach((a) => a.updatePlaybackRate(rate));
      }
      if (ref.playState !== 'paused' && Math.abs(Number(ref.currentTime ?? 0) - want) > 60) {
        setAll(want);
      }
    }
    seenRate = rate;
  };
  let iv = 0;
  const start = () => {
    // animacja sama trzyma czas, a zegary okien są ekstrapolowane: 4 sprawdzenia na sekundę łapią pauzę i dryf
    if (live && !iv) iv = window.setInterval(sync, 250);
  };
  const stop = () => {
    window.clearInterval(iv);
    iv = 0;
  };
  const onVis = () => {
    if (document.hidden) stop();
    else {
      sync();
      start();
    }
  };
  // w pauzie jedno sprawdzenie zatrzymuje animację; wznowienie i tak buduje efekt od nowa
  if (!live) sync();
  if (!document.hidden) start();
  document.addEventListener('visibilitychange', onVis);
  return () => {
    stop();
    document.removeEventListener('visibilitychange', onVis);
  };
}

function runTransformWipe(
  wrap: HTMLElement,
  fill: HTMLElement,
  span: number,
  pos: () => number,
  live: boolean,
  words: Mark[] | undefined
): () => void {
  const durMs = span * 1000;
  let layers: HTMLElement[] = [];
  let anims: Animation[] = [];

  const build = () => {
    const W = fill.offsetWidth;
    const H = fill.offsetHeight;
    const rows = measureRows(fill);
    if (!rows.length) return;
    const wasPaused = anims.some((a) => a.playState === 'paused');
    anims.forEach((a) => a.cancel());
    layers.forEach((l) => l.remove());
    layers = [];
    anims = [];
    const feather = Math.max(
      8,
      Math.round(parseFloat(getComputedStyle(fill).fontSize || '16') * 0.9)
    );
    const marks: Mark[] = [
      [0, 0],
      ...(words ? wordMarks(fill, rows, words, span) : []),
      [span, rowsEnd(rows)],
    ];
    for (const row of rows) {
      const lead = Math.min(row.x, 24);
      const left = row.x - lead;
      const full = row.w + lead + feather;
      const clipper = document.createElement('span');
      clipper.className = 'lyric-karaoke-clip';
      clipper.setAttribute('aria-hidden', 'true');
      // stan bazowy to pusta linia: klatka bez animacji nie może błysnąć całym tekstem
      clipper.style.cssText = `inset:auto;left:${left}px;top:${row.y0}px;width:${full}px;height:${row.y1 - row.y0}px;transform:translate3d(${-full}px,0,0);`;
      const copy = fill.cloneNode(true) as HTMLElement;
      copy.classList.add('lyric-karaoke-fill-moving');
      copy.style.cssText = `inset:auto;position:absolute;left:${-left}px;top:${-row.y0}px;width:${W}px;height:${H}px;transform:translate3d(${full}px,0,0);`;
      clipper.appendChild(copy);
      wrap.appendChild(clipper);
      const timing: KeyframeAnimationOptions = {
        duration: durMs,
        easing: wipeEasing(durMs),
        fill: 'both',
      };
      const frames = rowFrames(marks, span, row.at, row.w);
      // miękka krawędź wyprzedza tekst tym bardziej, im bliżej końca wiersza, więc ostatnia litera jest pełna
      const slide = (way: number) =>
        frames.map(([offset, part]) => ({
          offset,
          transform: `translate3d(${(way * (full - lead) * (1 - part)).toFixed(2)}px, 0, 0)`,
        }));
      anims.push(clipper.animate(slide(-1), timing), copy.animate(slide(1), timing));
      layers.push(clipper);
    }
    fill.style.visibility = 'hidden';
    const ms = Math.max(0, Math.min(span, pos())) * 1000;
    anims.forEach((a) => (a.currentTime = ms));
    if (wasPaused) anims.forEach((a) => a.pause());
  };

  build();
  const stopLayout = watchLayout(fill, build);
  const stopSync = driveWipe(
    () => anims,
    span,
    pos,
    () => {},
    live
  );
  return () => {
    stopSync();
    stopLayout();
    anims.forEach((a) => a.cancel());
    layers.forEach((l) => l.remove());
    fill.style.visibility = '';
  };
}

// pierwsza litera hebrajska lub arabska: wypełnienie idzie od lewej, więc taka linia zostaje bez niego
const RTL_FIRST = /^\P{L}*[\p{Script=Hebrew}\p{Script=Arabic}\p{Script=Syriac}\p{Script=Thaana}]/u;

type Props = {
  text: string;
  ruby?: Ruby | null;
  /** Czasy słów, gdy źródło je podaje; inaczej linia wypełnia się równo. */
  words?: Mark[];
  /** Długość tekstu, którego znaki liczy `words`; zapis łaciński jest dłuższy od kanji, a czas ma ten sam. */
  wordsOf?: number;
  active: boolean;
  start: number;
  end: number;
  getProgress?: () => number;
  // bez tego zegar synchronizacji tyka 4 razy na sekundę także w pauzie
  playing?: boolean;
};

export const LyricKaraokeText = memo(function LyricKaraokeText({
  text,
  ruby,
  words,
  wordsOf,
  active: activeProp,
  start,
  end,
  getProgress,
  playing = true,
}: Props) {
  const wrapRef = useRef<HTMLSpanElement>(null);
  const light = useLightLyrics();
  const [onScreen, setOnScreen] = useState(true);
  useEffect(() => {
    if (!activeProp || light) return;
    const el = wrapRef.current;
    if (!el || typeof IntersectionObserver !== 'function') return;
    const io = new IntersectionObserver((entries) => {
      const e = entries[entries.length - 1];
      if (e) setOnScreen(e.isIntersecting);
    });
    io.observe(el);
    return () => {
      io.disconnect();
      setOnScreen(true);
    };
  }, [activeProp, light]);
  const active = activeProp && !light && !RTL_FIRST.test(text);
  const animate = active && onScreen;

  useEffect(() => {
    if (!animate) return;
    const el = wrapRef.current;
    if (!el) return;
    const span = Math.max(0.32, end - start, words?.[words.length - 1]?.[0] ?? 0);
    const pos = () => (getProgress?.() ?? start) - start;

    const fill = el.querySelector<HTMLElement>('.lyric-karaoke-fill');
    if (fill && typeof fill.animate === 'function') {
      const scale = wordsOf ? text.length / wordsOf : 1;
      const marks = words?.map(([t, chars]): Mark => [t, Math.round(chars * scale)]);
      return runTransformWipe(el, fill, span, pos, playing, marks);
    }

    let raf = 0;
    const tick = () => {
      const p = Math.max(0, Math.min(1, pos() / span));
      el.style.setProperty('--karaoke-p', `${(p * 100).toFixed(2)}%`);
      if (playing) raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [animate, start, end, getProgress, playing, ruby, words, wordsOf, text]);

  // poświata rysuje drugi raz sam tekst; z kaną nad kanji układ byłby inny, więc jej tam nie ma
  const shadow = ruby ? undefined : text;
  const shown = ruby ? <RubyText ruby={ruby} /> : text;
  if (!active) {
    return (
      <span className="lyric-row-text" data-text={shadow} dir="auto">
        {shown}
      </span>
    );
  }

  return (
    <span className="lyric-row-text lyric-karaoke" data-text={shadow} ref={wrapRef} dir="auto">
      <span className="lyric-karaoke-base">{shown}</span>
      <span className="lyric-karaoke-fill" aria-hidden="true">
        {shown}
      </span>
    </span>
  );
});
