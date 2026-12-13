import { useEffect, useState } from 'react';
import type { Track } from '../../api/youtube';
import type { Strings } from '../../i18n';
import { pluginManager } from '../../plugins';
import { autoLiked, MIX_SIZES, setMixSize, useMixSize } from '../../plugins/autoDownloads';
import { inOfflineMix } from '../../plugins/downloadMarks';
import {
  downloadLyrics,
  downloadTags,
  type DownloadEntry,
  DOWNLOAD_LIMITS_GB,
  entryToTrack,
  formatBytes,
  getDownloadLimitGb,
  listDownloads,
  nearDownloadLimit,
  setDownloadLimitGb,
} from '../../plugins/offlineDownloads';
import { FlagRow } from '../ui/FlagRow';
import { OptionRow } from '../ui/OptionRow';
import { Select } from '../ui/Select';

/** Sposób pobierania; sama lista pobranych jest w Bibliotece. */
export function DownloadsSettings({
  t,
  onPlayTrack,
  onOpenList,
}: {
  t: Strings;
  onPlayTrack?: (track: Track, list: Track[]) => void;
  onOpenList: () => void;
}) {
  const [items, setItems] = useState<DownloadEntry[]>([]);
  const [limitGb, setLimitGb] = useState(getDownloadLimitGb);
  const tagsOn = downloadTags.useValue();
  const mixSize = useMixSize();
  useEffect(() => void listDownloads().then(setItems), []);

  const total = items.reduce((a, i) => a + i.size, 0);
  const inMix = new Set(inOfflineMix(items.map((i) => i.id)));
  const mix = items.filter((i) => inMix.has(i.id)).map(entryToTrack);
  // wyłączona wtyczka nie wczytałaby plików, które właśnie mają się pobierać
  const turnOn = () => pluginManager.setEnabled('offline-downloads', true);

  return (
    <div className="plugin-setting-col" data-testid="downloads-settings">
      <p className="plugin-desc">{t.dlHint}</p>
      <FlagRow flag={downloadTags} label={t.dlTags} desc={t.dlTagsDesc} />
      {tagsOn && <FlagRow flag={downloadLyrics} label={t.dlLyrics} desc={t.dlLyricsDesc} />}
      <FlagRow flag={autoLiked} label={t.dlLiked} desc={t.dlLikedDesc} onChanged={turnOn} />
      <OptionRow label={t.dlMix} desc={t.dlMixDesc}>
        {mix.length > 0 && onPlayTrack && (
          <button type="button" className="np-cancel-btn" onClick={() => onPlayTrack(mix[0], mix)}>
            {t.dlPlay}
          </button>
        )}
        <Select
          value={mixSize}
          ariaLabel={t.dlMix}
          options={MIX_SIZES.map((n) => ({
            value: n,
            label: n ? t.dlMixSongs.replace('{n}', String(n)) : t.reverbOff,
          }))}
          onChange={(n) => {
            setMixSize(n);
            if (n) turnOn();
          }}
        />
      </OptionRow>
      <div className="dl-export-row">
        <span className="plugin-desc">{t.dlLimit}</span>
        <Select
          value={limitGb}
          ariaLabel={t.dlLimit}
          options={DOWNLOAD_LIMITS_GB.map((gb) => ({
            value: gb,
            label: gb ? `${gb} GB` : t.dlLimitNone,
          }))}
          onChange={(gb) => {
            setDownloadLimitGb(gb);
            setLimitGb(gb);
          }}
        />
      </div>
      {nearDownloadLimit(total, limitGb) && (
        <p className="plugin-desc" data-testid="dl-limit-near">
          {t.dlLimitNear
            .replace('{size}', () => formatBytes(total))
            .replace('{limit}', () => `${limitGb} GB`)}
        </p>
      )}
      <div>
        <button type="button" className="np-cancel-btn" data-testid="dl-list" onClick={onOpenList}>
          {t.openDownloads}
        </button>
      </div>
    </div>
  );
}
