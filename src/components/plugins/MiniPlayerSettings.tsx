import type { translations } from '../../i18n';
import {
  miniCard,
  miniHidden,
  miniLyrics,
  MINI_PARTS,
  type MiniPart,
} from '../../plugins/miniPlayer';
import { FlagRow } from '../ui/FlagRow';
import { LinuxNote } from './LinuxNotes';

type T = (typeof translations)['en'];

const PART_LABEL: Record<MiniPart, keyof T> = {
  play: 'miniShowPlay',
  seek: 'miniShowSeek',
  like: 'miniShowLike',
  prev: 'miniShowPrev',
  next: 'miniShowNext',
  volume: 'miniShowVolume',
};

export function MiniPlayerSettings({ t }: { t: T }) {
  return (
    <div className="plugin-setting-col" data-testid="mini-player-settings">
      <LinuxNote t={t} about="noPin" />
      <FlagRow flag={miniCard} label={t.miniCard} desc={t.miniCardDesc} />
      <FlagRow flag={miniLyrics} label={t.miniLyrics} desc={t.miniLyricsDesc} />
      {MINI_PARTS.map((p) => (
        <FlagRow key={p} flag={miniHidden[p]} inverted label={t[PART_LABEL[p]]} />
      ))}
    </div>
  );
}
