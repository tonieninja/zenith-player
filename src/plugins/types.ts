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
  /** Wbudowana funkcja odtwarzacza: 'always' zawsze działa, 'toggle' ma przełącznik w ustawieniach, nie we wtyczkach. */
  core?: 'always' | 'toggle';
  /** Systemy, na których wtyczka w ogóle może działać; gdzie indziej jej nie ma na liście ani w menedżerze. */
  platforms?: ('windows' | 'macos' | 'linux')[];
  onNowPlaying?(info: NowPlayingInfo | null): void;
  onTrackChange?(info: NowPlayingInfo | null, previousId: string | null): void;
  onPlayStateChange?(isPlaying: boolean): void;
  onSeek?(position: number): void;
  /** Co najmniej co pół sekundy w trakcie grania, w sekundach. */
  onProgress?(position: number, duration: number): void;
  onAppFocus?(focused: boolean): void;
  onEnable?(): void;
  onDisable?(): void;
}
