import { beforeEach, describe, expect, it } from 'vitest';
import { getTrimTails, saveTrimTails } from '../plugins/playbackSpeed';

describe('trim quiet endings', () => {
  beforeEach(() => localStorage.clear());

  it('is off until turned on and needs the speed plugin', () => {
    expect(getTrimTails(true)).toBe(false);
    saveTrimTails(true);
    expect(getTrimTails(true)).toBe(true);
    expect(getTrimTails(false)).toBe(false);
    saveTrimTails(false);
    expect(getTrimTails(true)).toBe(false);
  });
});
