import { describe, expect, it } from 'vitest';
import manifestText from '../../extension/manifest.json?raw';
import videoIdSource from '../../extension/video-id.js?raw';
import { LANGUAGES } from '../i18n';

const files = Object.keys(import.meta.glob('../../extension/**/*')).map((f) =>
  f.replace('../../extension/', '')
);
const locales = import.meta.glob<string>('../../extension/_locales/*/messages.json', {
  query: '?raw',
  import: 'default',
  eager: true,
});
const messages: Record<string, Record<string, { message: string }>> = Object.fromEntries(
  Object.entries(locales).map(([f, text]) => [f.split('/').at(-2), JSON.parse(text)])
);
const videoId = new Function(`${videoIdSource}; return zenithVideoId;`)() as (
  href: string
) => string | null;

describe('browser extension', () => {
  it('finds the video in every YouTube link shape and nothing else', () => {
    const id = 'HyHNuVaZJ-k';
    for (const url of [
      `https://music.youtube.com/watch?v=${id}&list=RDAMVM`,
      `https://www.youtube.com/watch?feature=share&v=${id}`,
      `https://m.youtube.com/watch?v=${id}`,
      `https://youtu.be/${id}?t=42`,
      `https://www.youtube.com/shorts/${id}`,
      `https://youtube.com/live/${id}`,
    ])
      expect(videoId(url), url).toBe(id);
    for (const url of [
      'https://music.youtube.com/',
      'https://www.youtube.com/watch?v=short',
      `https://www.youtube.com/results?search_query=${id}`,
      `https://evil.example/watch?v=${id}`,
      `https://youtube.com.evil.example/watch?v=${id}`,
      'not a url',
    ])
      expect(videoId(url), url).toBeNull();
  });

  it('asks only for the two YouTube sites and points at files that exist', () => {
    const m = JSON.parse(manifestText);
    expect(m.permissions).toEqual(['contextMenus']);
    expect(m.host_permissions).toBeUndefined();
    expect(m.content_scripts.flatMap((c: { matches: string[] }) => c.matches)).toEqual([
      'https://www.youtube.com/*',
      'https://music.youtube.com/*',
    ]);
    const used = [
      ...Object.values(m.icons as Record<string, string>),
      m.background.service_worker,
      ...m.background.scripts,
      ...m.content_scripts.flatMap((c: { js: string[] }) => c.js),
    ];
    for (const f of used) expect(files, f).toContain(f);
    expect(m.browser_specific_settings.gecko.data_collection_permissions.required).toEqual([
      'none',
    ]);
  });

  it('has every message in the same languages as the app', () => {
    expect(Object.keys(messages).sort()).toEqual(
      LANGUAGES.map((l) => l.code.replace('-', '_')).sort()
    );
    for (const [code, msgs] of Object.entries(messages)) {
      expect(Object.keys(msgs).sort(), code).toEqual(Object.keys(messages.en).sort());
      // Chrome Web Store odrzuca dłuższy opis
      expect(msgs.extDescription.message.length, code).toBeLessThanOrEqual(132);
    }
  });
});
