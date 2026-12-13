import { ZenithPlugin } from './types';

export const animatedCoverPlugin: ZenithPlugin = {
  id: 'animated-cover',
  name: 'Animated covers',
  description:
    'Plays a short silent loop from the music video in place of the cover art, cut from its most replayed moment.',
  defaultEnabled: false,
};
