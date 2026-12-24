// Types for Zenith plugins, API version 2. Put this file next to main.js for completion in your editor.

interface ZenithTrack {
  id: string;
  title: string;
  artist: string;
  album: string;
  cover: string;
}

interface ZenithState {
  playing: boolean;
  /** Seconds. */
  position: number;
  /** Seconds, 0 until it's known. */
  duration: number;
}

interface ZenithTick {
  position: number;
  duration: number;
}

interface ZenithPlayer {
  play(): void;
  pause(): void;
  toggle(): void;
  next(): void;
  previous(): void;
  seek(seconds: number): void;
  /** 0 to 1. */
  setVolume(volume: number): void;
  toggleMute(): void;
}

interface ZenithStorage {
  /** null when nothing was saved under this key. */
  get<T = unknown>(key: string): T | null;
  /** Up to 64 KB of JSON for the whole plugin. */
  set(key: string, value: unknown): void;
}

interface Zenith {
  on(event: 'track', handler: (track: ZenithTrack) => void): void;
  on(event: 'state', handler: (state: ZenithState) => void): void;
  /** Once a second while playing. */
  on(event: 'tick', handler: (tick: ZenithTick) => void): void;
  /** Settings → System and updates → Logs, at most 30 lines a minute. */
  log(...args: unknown[]): void;
  /** Only with the "player" permission. At most 10 commands a second. */
  player: ZenithPlayer;
  /** Your "settings" from manifest.json with what the user picked. A change starts the script again. */
  readonly settings: Readonly<Record<string, boolean | number | string>>;
  /** Only with the "storage" permission. */
  storage: ZenithStorage;
}

declare const zenith: Zenith;
