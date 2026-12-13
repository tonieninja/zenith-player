import { ZenithPlugin } from './types';

export const ambientGlowPlugin: ZenithPlugin = {
  id: 'ambient-glow',
  name: 'Ambient cover glow',
  description: 'Tints the player backdrop with colors sampled from the current album art.',
  defaultEnabled: false,
};
