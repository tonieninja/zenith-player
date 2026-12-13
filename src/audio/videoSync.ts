export const VIDEO_DRIFT_MAX = 0.3;

export type AudioClock = { t: number; paused: boolean; buffering: boolean; rate: number };

const VIDEO_DRIFT_OK = 0.05;
const VIDEO_CATCH_UP = 0.05;

export function videoStep(audio: AudioClock, videoTime: number) {
  const drift = videoTime - audio.t;
  const nudge = Math.abs(drift) > VIDEO_DRIFT_OK ? -Math.sign(drift) * VIDEO_CATCH_UP : 0;
  return {
    play: !audio.paused && !audio.buffering,
    rate: audio.rate * (1 + nudge),
    seekTo: Math.abs(drift) > VIDEO_DRIFT_MAX ? audio.t : null,
  };
}

export function proxiedId(src: string): string | null {
  return /\/(?:zenith|offline)\/[^/]+\/([\w-]{11})(?:[?#]|$)/.exec(src)?.[1] ?? null;
}

const HEIGHTS = [360, 480, 720, 1080, 1440];

export const videoHeight = (px: number): number =>
  HEIGHTS.find((h) => h >= px * 0.9) ?? HEIGHTS[HEIGHTS.length - 1];
