import { ZenithPlugin } from './types';

export const trackNotifyPlugin: ZenithPlugin = {
  id: 'track-notify',
  name: 'Song notifications',
  description:
    'Shows the new song and its cover in a system notification while Zenith is in the tray or minimized.',
  defaultEnabled: false,
  platforms: ['windows', 'linux'],
};
