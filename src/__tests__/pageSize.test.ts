import { describe, expect, it } from 'vitest';
import { pageSizeFor } from '../hooks/useResponsivePageSize';

describe('pageSizeFor', () => {
  it('keeps eight cards on a 1080p window', () => {
    expect(pageSizeFor(1650, 176, 8, 2, 210)).toBe(8);
  });
  it('adds cards on 2.5K and 4K instead of growing them past ~210 px', () => {
    expect(pageSizeFor(2248, 176, 8, 2, 210)).toBe(10);
    expect(pageSizeFor(3528, 176, 8, 2, 210)).toBe(16);
  });
  it('narrow windows still fit by the minimum card width', () => {
    expect(pageSizeFor(1100, 176, 8, 2, 210)).toBe(6);
    expect(pageSizeFor(200, 176, 8, 2, 210)).toBe(2);
  });
  it('without an ideal width the cap stays fixed', () => {
    expect(pageSizeFor(3528, 176, 8)).toBe(8);
  });
});
