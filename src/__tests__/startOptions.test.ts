import { beforeEach, describe, expect, it } from 'vitest';
import {
  clearPersistedQueue,
  loadPersistedQueue,
  playOnStart,
  savePersistedQueue,
  setQueueStart,
  unshuffledOrder,
} from '../plugins/queuePersist';
import {
  rememberFlags,
  saveLoopMode,
  saveMuted,
  saveShowRemaining,
  startupLoopMode,
  startupMuted,
  startupShowRemaining,
} from '../plugins/rememberSession';
import { saveRememberedVolume, setFixedVolume, startupVolume } from '../plugins/rememberVolume';
import { volumeGain } from '../audio/dualAudio';

const track = (id: string) => ({ id, type: 'track' as const, title: id, artist: 'A', cover: '' });

beforeEach(() => {
  localStorage.clear();
  for (const f of Object.values(rememberFlags)) f.set(true);
  rememberFlags.muted.set(false);
});

describe('startupVolume', () => {
  it('uses the last level while volume is remembered, the start level otherwise', () => {
    expect(startupVolume()).toBeNull();
    saveRememberedVolume(0.37);
    expect(startupVolume()).toBe(0.37);
    setFixedVolume(0.2);
    expect(startupVolume()).toBe(0.37);
    rememberFlags.volume.set(false);
    expect(startupVolume()).toBe(0.2);
    rememberFlags.volume.set(true);
    expect(startupVolume()).toBe(0.37);
  });

  it('keeps the loudness of a level saved before the slider became cubic', () => {
    localStorage.setItem('zenith_volume', '0.125');
    localStorage.setItem('zenith_volume_fixed', '0.008');
    expect(startupVolume()).toBe(0.5);
    expect(startupVolume()).toBe(0.5);
    rememberFlags.volume.set(false);
    expect(startupVolume()).toBeCloseTo(0.2);
    expect(volumeGain(0.5)).toBe(0.125);
  });

  it('starts at half volume when the start level was never set', () => {
    rememberFlags.volume.set(false);
    expect(startupVolume()).toBe(0.5);
  });
});

describe('remembered buttons', () => {
  it('brings back repeat and time left only while their switches are on', () => {
    saveLoopMode('one');
    saveShowRemaining(true);
    expect(startupLoopMode()).toBe('one');
    expect(startupShowRemaining()).toBe(true);
    rememberFlags.loop.set(false);
    rememberFlags.remaining.set(false);
    expect(startupLoopMode()).toBe('off');
    expect(startupShowRemaining()).toBe(false);
  });

  it('does not restore mute unless asked to', () => {
    saveMuted(true);
    expect(startupMuted()).toBe(false);
    rememberFlags.muted.set(true);
    expect(startupMuted()).toBe(true);
  });

  it('keeps the queue and the order from before shuffle', () => {
    const q = ['c', 'a', 'b'].map(track);
    savePersistedQueue(q, 0, 'Mix', 5, true, null, ['a', 'b', 'c', 'gone']);
    const saved = loadPersistedQueue()!;
    expect(saved.shuffle).toEqual(['a', 'b', 'c']);
    expect(unshuffledOrder(saved.queue, saved.shuffle!)!.map((t) => t.id)).toEqual(['a', 'b', 'c']);
    savePersistedQueue(q, 0, 'Mix');
    expect(loadPersistedQueue()!.shuffle).toBeUndefined();
    clearPersistedQueue();
    expect(loadPersistedQueue()).toBeNull();
  });
});

describe('playOnStart', () => {
  it('follows the state at close by default and the choice once made', () => {
    expect(playOnStart(true)).toBe(true);
    expect(playOnStart(false)).toBe(false);
    setQueueStart('play');
    expect(playOnStart(false)).toBe(true);
    setQueueStart('pause');
    expect(playOnStart(true)).toBe(false);
  });
});
