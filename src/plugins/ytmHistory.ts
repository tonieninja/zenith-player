import { invoke } from '@tauri-apps/api/core';
import { createScrobbler } from './scrobbler';

export const ytmHistoryPlugin = {
  ...createScrobbler({
    id: 'ytm-history',
    name: 'Send listening history to YouTube Music',
    description:
      'After you hear half a song (4 minutes at most), Zenith reports the play to YouTube Music like the official app, so it lands in your account history.',
    queueKey: 'zenith.ytmhistory.queue',
    nowPlaying: async () => undefined,
    // bez kolejki: odsłuch offline albo nieudany nie wraca później jako odtworzenie o innej porze
    submit: async (t) => {
      if (navigator.onLine && t.video_id)
        await invoke('ytm_report_play', { id: t.video_id }).catch(() => undefined);
    },
  }),
  core: 'toggle' as const,
};
