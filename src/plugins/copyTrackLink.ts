import { ZenithPlugin } from './types';

// sam identyfikator utworu, bez si= i innych parametrów śledzących z przycisku Udostępnij w YouTube
export function trackLink(id: string, seconds?: number): string {
  const url = `https://music.youtube.com/watch?v=${encodeURIComponent(id)}`;
  const t = Math.floor(seconds ?? 0);
  return t > 0 ? `${url}&t=${t}` : url;
}

export const copyTrackLink = (id: string, seconds?: number) => copyLink(trackLink(id, seconds));

export async function copyLink(url: string): Promise<boolean> {
  try {
    const { writeText } = await import('@tauri-apps/plugin-clipboard-manager');
    await writeText(url);
    return true;
  } catch {
    return navigator.clipboard
      ?.writeText(url)
      .then(() => true)
      .catch(() => false);
  }
}

export const copyTrackLinkPlugin: ZenithPlugin = {
  id: 'copy-track-link',
  name: 'Copy track link',
  category: 'integrations',
  description:
    'Right click the cover in the player to copy a YouTube Music link that starts at the current time.',
  defaultEnabled: false,
};
