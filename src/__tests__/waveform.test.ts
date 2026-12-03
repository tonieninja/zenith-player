import { describe, expect, it } from 'vitest';
import { waveMask } from '../utils/waveform';

describe('waveMask', () => {
  it('draws one bar per level, silence still visible', () => {
    const css = waveMask([0, 255, 300]);
    expect(css.startsWith('url("data:image/svg+xml,')).toBe(true);
    const svg = decodeURIComponent(css.slice(24, -2));
    expect(svg).toContain('viewBox="0 0 3 32"');
    expect(svg.match(/M\d+ /g)).toHaveLength(3);
    expect(svg).toContain('M0 15.3h0.7v1.5');
    expect(svg).toContain('M1 1.0h0.7v30.0');
    expect(svg).toContain('M2 1.0h0.7v30.0');
  });
});
