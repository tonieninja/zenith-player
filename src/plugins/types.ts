export interface NowPlayingInfo {
  id: string;
  title: string;
  artist: string;
  duration: number;
  position: number;
  isPlaying: boolean;
  coverUrl?: string;
  context?: string;
  artistId?: string;
  album?: string;
}

export interface ZenithPlugin {
  id: string;
  name: string;
  description: string;
  defaultEnabled: boolean;
  /** Działa zawsze i nie ma przełącznika. */
  always?: true;
  /** Niszowy dodatek: stoi w Wtyczkach z tą etykietą, a reszta ma przełącznik w ustawieniach. */
  extra?: 'sound' | 'control' | 'integrations';
  /** Systemy, na których wtyczka w ogóle może działać; gdzie indziej jej nie ma na liście ani w menedżerze. */
  platforms?: ('windows' | 'macos' | 'linux')[];
  onNowPlaying?(info: NowPlayingInfo | null): void;
  onTrackChange?(info: NowPlayingInfo | null, previousId: string | null): void | Promise<void>;
  onPlayStateChange?(isPlaying: boolean): void;
  onSeek?(position: number): void;
  /** Co najmniej co pół sekundy w trakcie grania, w sekundach. */
  onProgress?(position: number, duration: number): void;
  onAppFocus?(focused: boolean): void;
  onEnable?(): void | Promise<void>;
  onDisable?(): void | Promise<void>;
}
