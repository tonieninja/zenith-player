import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn(async (cmd: string, _args?: unknown): Promise<unknown> =>
  cmd === 'zaudio_output_devices' ? ['Speakers', 'Headphones'] : undefined
);
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...a: unknown[]) => invoke(...(a as [string])),
}));

const { AudioOutputSettings, exclusiveNote } = await import('../components/AudioOutputSettings');
const { EXCLUSIVE_KEY, OUTPUT_DEVICE_KEY } = await import('../audio/engine');
const { translations } = await import('../i18n');

const WINDOWS_UA = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Edg/131.0.0.0';
const LINUX_UA = 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko)';

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});
afterEach(() => {
  localStorage.clear();
  invoke.mockClear();
  vi.restoreAllMocks();
  document.body.innerHTML = '';
});

async function mount() {
  const el = document.createElement('div');
  document.body.appendChild(el);
  await act(async () => createRoot(el).render(<AudioOutputSettings lang="en" />));
  return el;
}

const open = (el: HTMLElement) =>
  act(() => el.querySelector<HTMLElement>('.zen-select-trigger')!.click());
const options = (el: HTMLElement) =>
  [...el.querySelectorAll('[role="option"]')].map((o) => o.textContent);

describe('audio output setting', () => {
  it('lists devices, saves the pick and goes back to the system default', async () => {
    const el = await mount();
    open(el);
    expect(options(el)).toEqual(['System default', 'Speakers', 'Headphones']);
    act(() => [...el.querySelectorAll<HTMLElement>('[role="option"]')][2].click());
    expect(localStorage.getItem(OUTPUT_DEVICE_KEY)).toBe('Headphones');
    expect(invoke).toHaveBeenLastCalledWith('zaudio_set_output_device', { name: 'Headphones' });
    open(el);
    act(() => [...el.querySelectorAll<HTMLElement>('[role="option"]')][0].click());
    expect(localStorage.getItem(OUTPUT_DEVICE_KEY)).toBeNull();
    expect(invoke).toHaveBeenLastCalledWith('zaudio_set_output_device', { name: null });
  });

  it('bit-perfect toggle is saved and sent to the engine on Windows', async () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(WINDOWS_UA);
    const el = await mount();
    const toggle = el.querySelector<HTMLElement>('[role="switch"]')!;
    expect(toggle.getAttribute('aria-checked')).toBe('false');
    expect(el.textContent).toContain('Bit-perfect (exclusive)');
    act(() => toggle.click());
    expect(toggle.getAttribute('aria-checked')).toBe('true');
    expect(localStorage.getItem(EXCLUSIVE_KEY)).toBe('1');
    expect(invoke).toHaveBeenLastCalledWith('zaudio_set_exclusive', { on: true });
    act(() => toggle.click());
    expect(localStorage.getItem(EXCLUSIVE_KEY)).toBeNull();
    expect(invoke).toHaveBeenLastCalledWith('zaudio_set_exclusive', { on: false });
  });

  it('restores the saved bit-perfect state and hides it outside Windows', async () => {
    localStorage.setItem(EXCLUSIVE_KEY, '1');
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(WINDOWS_UA);
    let el = await mount();
    expect(el.querySelector('[role="switch"]')?.getAttribute('aria-checked')).toBe('true');
    document.body.innerHTML = '';
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(LINUX_UA);
    el = await mount();
    expect(el.querySelector('[role="switch"]')).toBeNull();
  });

  it('explains why the engine is not bit-perfect', () => {
    const t = translations.en;
    expect(exclusiveNote(t, { reason: 'busy', from: 0, to: 0 })).toBe(
      'Bit-perfect is off: another app is using the device.'
    );
    expect(exclusiveNote(t, { reason: 'resampled', from: 44100, to: 48000 })).toBe(
      "Not bit-perfect: the device doesn't take 44.1 kHz, so it plays at 48.0 kHz."
    );
    expect(exclusiveNote(t, { reason: 'something new', from: 0, to: 0 })).toBe(
      t.audioExclusiveError
    );
  });

  it('keeps an unplugged saved device visible instead of dropping it', async () => {
    localStorage.setItem(OUTPUT_DEVICE_KEY, 'USB DAC');
    const el = await mount();
    expect(el.querySelector('.zen-select-value')?.textContent).toBe('USB DAC (not connected)');
    open(el);
    expect(options(el)).toEqual([
      'System default',
      'Speakers',
      'Headphones',
      'USB DAC (not connected)',
    ]);
  });
});
