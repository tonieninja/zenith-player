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

export type PluginCategory =
  'playback' | 'sound' | 'lyrics' | 'control' | 'integrations' | 'interface';

export const PLUGIN_CATEGORY_ORDER: PluginCategory[] = [
  'playback',
  'sound',
  'lyrics',
  'control',
  'integrations',
  'interface',
];

export interface ZenithPlugin {
  id: string;
  name: string;
  description: string;
  category: PluginCategory;
  defaultEnabled: boolean;
  core?: 'always' | 'toggle';
  platforms?: ('windows' | 'macos' | 'linux')[];
  onNowPlaying?(info: NowPlayingInfo | null): void;
  onTrackChange?(info: NowPlayingInfo | null, previousId: string | null): void;
  onPlayStateChange?(isPlaying: boolean): void;
  onSeek?(position: number): void;
  onProgress?(position: number, duration: number): void;
  onAppFocus?(focused: boolean): void;
  onEnable?(): void;
  onDisable?(): void;
}
