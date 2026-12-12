import { ZenithPlugin } from './types';

export const musicVideoPlugin: ZenithPlugin = {
  id: 'music-video',
  name: 'Music video',
  description:
    'Plays the music video in place of the cover art, up to 1440p in full screen. The Audio and Video buttons under the cover switch it for any song; when the song itself has no picture, Zenith plays its music video instead.',
  defaultEnabled: false,
};
