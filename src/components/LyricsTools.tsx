import { useState } from 'react';
import {
  AArrowDown,
  AArrowUp,
  Languages,
  MicVocal,
  Minus,
  MonitorUp,
  PictureInPicture2,
  Plus,
} from 'lucide-react';
import { translations, type Language } from '../i18n';
import { furiganaLyrics, romanizeLyrics, translateLyrics } from '../lyrics/extras';
import { lyricsFix } from '../lyrics/fixes';
import {
  LYRICS_SCALE_MAX,
  LYRICS_SCALE_MIN,
  setLyricsScale,
  useLyricsScale,
} from '../lyrics/scale';
import { setSongLyricsOffset } from '../plugins/lyricsOverlay';

const STEP_MS = 500;
const LIMIT_MS = 30_000;

/** Przełączniki nad tekstem; przesunięcie dotyczy tylko tego utworu, więc montuj z `key={trackId}`. */
export function LyricsTools({
  trackId,
  overlay,
  secondScreen,
  lang,
  onToggle,
  kanji,
  karaoke,
}: {
  trackId: string;
  overlay: boolean;
  secondScreen: boolean;
  lang: Language;
  onToggle: (plugin: 'lyrics-overlay' | 'second-screen-lyrics') => void;
  /** Wycinanie wokalu; `job.id` pusty oznacza pobieranie plików, a nie liczenie utworu. */
  /** Japoński tekst z kanji: tylko wtedy jest nad czym pisać kanę. */
  kanji: boolean;
  karaoke?: {
    off: boolean;
    job: { id: string; pct: number } | null;
    toggle: () => void;
    /** Ile wokalu zostaje, 0–100. */
    level: number;
    setLevel: (v: number) => void;
  };
}) {
  const t = translations[lang];
  const roman = romanizeLyrics.useValue();
  const furigana = furiganaLyrics.useValue();
  const trans = translateLyrics.useValue();
  const scale = useLyricsScale();
  const [offset, setOffset] = useState(() => lyricsFix(trackId).offsetMs ?? 0);
  const shift = (ms: number) => {
    const next = Math.max(-LIMIT_MS, Math.min(LIMIT_MS, ms));
    setOffset(next);
    setSongLyricsOffset(trackId, next);
  };
  const seconds = new Intl.NumberFormat(lang, {
    minimumFractionDigits: 1,
    signDisplay: 'exceptZero',
  }).format(offset / 1000);

  const toggle = (
    on: boolean,
    label: string,
    desc: string,
    icon: React.ReactNode,
    run: () => void
  ) => (
    <button
      type="button"
      className={`lyrics-tool${on ? ' on' : ''}`}
      aria-pressed={on}
      aria-label={label}
      title={`${label}\n${desc}`}
      onClick={run}
    >
      {icon}
    </button>
  );
  const action = (label: string, icon: React.ReactNode, disabled: boolean, run: () => void) => (
    <button
      type="button"
      className="lyrics-tool"
      aria-label={label}
      title={label}
      disabled={disabled}
      onClick={run}
    >
      {icon}
    </button>
  );

  const job = karaoke?.job && (!karaoke.job.id || karaoke.job.id === trackId) ? karaoke.job : null;
  const karaokeLabel = !karaoke
    ? ''
    : job && !job.id
      ? t.karaokeDownloading.replace('{pct}', String(job.pct))
      : !karaoke.off
        ? t.karaokeVocals
        : job
          ? t.karaokePreparing.replace('{pct}', String(job.pct))
          : t.karaokeVocalsBack;

  return (
    <div className="lyrics-tools" role="toolbar" aria-label={t.lyricsTools}>
      <div className="lyrics-tools-group">
        {toggle(trans, t.lyricsTranslate, t.lyricsTranslateDesc, <Languages size={16} />, () =>
          translateLyrics.set(!trans)
        )}
        {toggle(
          roman,
          t.lyricsRomanize,
          t.lyricsRomanizeDesc,
          <span className="lyrics-tool-glyph" aria-hidden="true">
            あa
          </span>,
          () => romanizeLyrics.set(!roman)
        )}
        {kanji &&
          toggle(
            furigana,
            t.lyricsFurigana,
            t.lyricsFuriganaDesc,
            <span className="lyrics-tool-glyph" aria-hidden="true">
              ふり
            </span>,
            () => furiganaLyrics.set(!furigana)
          )}
        {karaoke && (
          <button
            type="button"
            className={`lyrics-tool karaoke-btn${karaoke.off ? ' on' : ''}${job ? ' busy' : ''}`}
            aria-pressed={karaoke.off}
            aria-label={karaokeLabel}
            title={karaokeLabel}
            data-testid="karaoke-btn"
            disabled={!!job && !job.id}
            onClick={karaoke.toggle}
          >
            <MicVocal size={16} />
          </button>
        )}
        {karaoke?.off && (
          <input
            type="range"
            className="karaoke-level"
            min={0}
            max={100}
            step={5}
            value={karaoke.level}
            aria-label={t.karaokeLevel}
            aria-valuetext={`${karaoke.level}%`}
            title={`${t.karaokeLevel}: ${karaoke.level}%`}
            onChange={(e) => karaoke.setLevel(Number(e.target.value))}
          />
        )}
      </div>
      <div className="lyrics-tools-group" role="group" aria-label={t.lyricsSyncOffset}>
        {action(t.lyricsLater, <Minus size={14} />, offset <= -LIMIT_MS, () =>
          shift(offset - STEP_MS)
        )}
        <button
          type="button"
          className="lyrics-tool lyrics-tool-value"
          title={t.lyricsShiftReset}
          aria-label={`${t.lyricsShiftReset} (${seconds} s)`}
          disabled={!offset}
          onClick={() => shift(0)}
        >
          {seconds} s
        </button>
        {action(t.lyricsEarlier, <Plus size={14} />, offset >= LIMIT_MS, () =>
          shift(offset + STEP_MS)
        )}
      </div>
      <div className="lyrics-tools-group" role="group" aria-label={t.overlayFontSize}>
        {action(t.lyricsSmaller, <AArrowDown size={16} />, scale <= LYRICS_SCALE_MIN, () =>
          setLyricsScale(scale - 10)
        )}
        {action(t.lyricsLarger, <AArrowUp size={16} />, scale >= LYRICS_SCALE_MAX, () =>
          setLyricsScale(scale + 10)
        )}
      </div>
      <div className="lyrics-tools-group">
        {toggle(
          overlay,
          t['pluginName_lyrics-overlay'],
          t['pluginDesc_lyrics-overlay'],
          <PictureInPicture2 size={16} />,
          () => onToggle('lyrics-overlay')
        )}
        {toggle(
          secondScreen,
          t['pluginName_second-screen-lyrics'],
          t['pluginDesc_second-screen-lyrics'],
          <MonitorUp size={16} />,
          () => onToggle('second-screen-lyrics')
        )}
      </div>
    </div>
  );
}
