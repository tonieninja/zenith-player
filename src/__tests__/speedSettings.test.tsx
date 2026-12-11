import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeAll, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}), emit: vi.fn() }));

const { PluginsPanel } = await import('../components/PluginsPanel');

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  Element.prototype.scrollIntoView = () => {};
});

it('shows the saved speed with the plugin off and leaves the sound alone', async () => {
  localStorage.setItem('zenith_playback_speed', '1.25');
  let rate = 1;
  const audio = {
    get playbackRate() {
      return rate;
    },
    set playbackRate(v: number) {
      rate = v;
    },
    currentTime: 0,
  };
  const el = document.createElement('div');
  document.body.appendChild(el);
  const noop = () => {};
  await act(async () =>
    createRoot(el).render(
      <PluginsPanel
        lang="en"
        pluginStates={{ 'playback-speed': false }}
        togglePlugin={noop}
        onClose={noop}
        discordClientId=""
        saveDiscordClientId={noop}
        audio={audio as never}
        only={['playback-speed']}
      />
    )
  );
  await act(async () => el.querySelector<HTMLButtonElement>('.plugin-card-expand')!.click());
  const trigger = el.querySelector<HTMLButtonElement>(
    '.zen-select-trigger[aria-label="Playback speed"]'
  )!;
  expect(trigger.textContent).toBe('1.25×');
  await act(async () => trigger.click());
  const option = [...el.querySelectorAll<HTMLElement>('[role="option"]')].find(
    (o) => o.textContent === '1.5×'
  )!;
  await act(async () => option.click());
  expect(localStorage.getItem('zenith_playback_speed')).toBe('1.5');
  expect(rate).toBe(1);
});

it('opens straight on the card it was asked for', async () => {
  const el = document.createElement('div');
  document.body.appendChild(el);
  const noop = () => {};
  await act(async () =>
    createRoot(el).render(
      <PluginsPanel
        lang="en"
        pluginStates={{}}
        togglePlugin={noop}
        onClose={noop}
        discordClientId=""
        saveDiscordClientId={noop}
        audio={{} as never}
        only={['playback-speed', 'sleep-timer']}
        openId="sleep-timer"
      />
    )
  );
  const open = [...el.querySelectorAll('.plugin-card-expand[aria-expanded="true"]')];
  expect(open.map((b) => b.getAttribute('aria-label'))).toEqual(['Sleep timer']);
});
