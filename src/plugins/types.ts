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
  always?: true;
  extra?: 'sound' | 'control' | 'integrations';
  platforms?: ('windows' | 'macos' | 'linux')[];
  onNowPlaying?(info: NowPlayingInfo | null): void;
  onTrackChange?(info: NowPlayingInfo | null, previousId: string | null): void | Promise<void>;
  onPlayStateChange?(isPlaying: boolean): void;
  onSeek?(position: number): void;
  onProgress?(position: number, duration: number): void;
  onAppFocus?(focused: boolean): void;
  onEnable?(): void | Promise<void>;
  onDisable?(): void | Promise<void>;
}
