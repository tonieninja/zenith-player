import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';

let answer: () => Promise<string>;
vi.mock('@tauri-apps/api/core', () => ({ invoke: () => answer() }));
const openUrl = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl }));

import { EpisodeAbout } from '../components/player/EpisodeAbout';

it('turns times and links of the description into buttons, and asks again after a failure', async () => {
  const seeks: number[] = [];
  const el = document.createElement('div');
  answer = () => Promise.reject(new Error('offline'));
  await act(async () =>
    createRoot(el).render(
      <EpisodeAbout id="a" lang="en" duration={600} onSeek={(t) => seeks.push(t)} />
    )
  );
  answer = async () => 'Links (https://example.com/a?b=1:23).\n1:05 Start\n11:00 Too far';
  await act(async () => el.querySelector('button')!.click());
  const link = el.querySelector('a')!;
  expect(link.href).toBe('https://example.com/a?b=1:23');
  act(() => link.click());
  expect(openUrl).toHaveBeenCalledWith('https://example.com/a?b=1:23');
  const times = [...el.querySelectorAll('button')];
  expect(times.map((b) => b.textContent)).toEqual(['1:05']);
  act(() => times[0].click());
  expect(seeks).toEqual([65]);
});
