import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { PlayerAudio } from '../audio/engine';

const { invoke, findVideoTwin, reducedMotion } = vi.hoisted(() => ({
  invoke: vi.fn(),
  findVideoTwin: vi.fn(),
  reducedMotion: vi.fn(() => false),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('../api/youtube', () => ({ findVideoTwin }));
vi.mock('../utils/motion', () => ({ reducedMotion }));
const { CoverLoop, loopStart } = await import('../components/player/CoverLoop');

const song = (id: string) => ({ id, title: 'Utwór', artist: 'Zespół', type: 'track' }) as never;
let root: Root;
let audio: EventTarget & { paused: boolean; currentTime: number; src: string };

const render = (id: string, playing = true) =>
  act(async () =>
    root.render(
      <CoverLoop audio={audio as unknown as PlayerAudio} track={song(id)} playing={playing} />
    )
  );
const tick = (t: number) =>
  act(async () => {
    audio.currentTime = t;
    audio.dispatchEvent(new Event('timeupdate'));
    await new Promise((r) => setTimeout(r));
  });
const video = () => document.querySelector('video');

beforeEach(() => {
  vi.clearAllMocks();
  document.body.innerHTML = '<div></div>';
  root = createRoot(document.body.firstElementChild!);
  audio = Object.assign(new EventTarget(), { paused: false, currentTime: 0, src: '' });
  HTMLMediaElement.prototype.play = vi.fn(async () => undefined);
  HTMLMediaElement.prototype.pause = vi.fn();
  HTMLMediaElement.prototype.load = vi.fn();
});
afterEach(() => act(async () => root.unmount()));

const play = (id: string) => (audio.src = `http://127.0.0.1:5000/zenith/token/${id}`);

it('starts the loop at the most replayed moment, away from the titles', () => {
  const heat: [number, number][] = [
    [0, 1],
    [60, 0.4],
    [120, 0.9],
    [236, 1],
  ];
  expect(loopStart(heat, 240)).toBe(120);
  expect(loopStart([], 200)).toBe(70);
  expect(loopStart([], 9)).toBeLessThan(2);
});

it('asks only once the song has played for a while and shows the picture of the song itself', async () => {
  invoke.mockImplementation(async (cmd: string) =>
    cmd === 'zvideo_stream' ? 'http://127.0.0.1:5000/v' : { chapters: [], heat: [] }
  );
  play('aaaaaaaaaaa');
  await render('aaaaaaaaaaa');
  await tick(2);
  expect(invoke).not.toHaveBeenCalled();
  await tick(5);
  expect(findVideoTwin).not.toHaveBeenCalled();
  expect(video()?.src).toBe('http://127.0.0.1:5000/v');
  expect(video()?.muted).toBe(true);
});

it('takes the music video when the song is only a still cover and remembers when there is none', async () => {
  invoke.mockImplementation(async (cmd: string, args: { videoId: string }) =>
    cmd === 'zvideo_stream'
      ? args.videoId === 'ccccccccccc'
        ? 'http://127.0.0.1:5000/c'
        : null
      : { chapters: [], heat: [] }
  );
  findVideoTwin.mockResolvedValueOnce({ id: 'ccccccccccc' });
  play('bbbbbbbbbbb');
  await render('bbbbbbbbbbb');
  await tick(5);
  expect(video()?.src).toBe('http://127.0.0.1:5000/c');

  findVideoTwin.mockResolvedValue(undefined);
  play('ddddddddddd');
  for (let i = 0; i < 2; i += 1) {
    await act(async () => root.render(null));
    await render('ddddddddddd');
    await tick(5);
  }
  expect(video()).toBeNull();
  expect(findVideoTwin).toHaveBeenCalledTimes(2);
});

it('stays a still cover when the system asks for less motion', async () => {
  reducedMotion.mockReturnValue(true);
  play('eeeeeeeeeee');
  await render('eeeeeeeeeee');
  await tick(5);
  expect(invoke).not.toHaveBeenCalled();
  reducedMotion.mockReturnValue(false);
});
