import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

const { TagsDialog } = await import('../components/LocalLibrary');

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});
afterEach(() => {
  invoke.mockReset();
  document.body.innerHTML = '';
});

const track = {
  id: 'aaaaaaaaaaa',
  type: 'track' as const,
  title: 'Hit',
  artist: 'Band',
  cover: '',
};

async function mount() {
  const el = document.createElement('div');
  document.body.appendChild(el);
  await act(async () =>
    createRoot(el).render(<TagsDialog lang="en" track={track} onClose={() => {}} />)
  );
  await act(async () => void (await new Promise((r) => setTimeout(r, 0))));
  return el;
}
const saveBtn = () => document.querySelector<HTMLButtonElement>('.np-create-btn')!;

describe('track tags dialog', () => {
  it('cannot save after the saved tags failed to load, so it never wipes them', async () => {
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'lib_track_tags') throw new Error('database is locked');
      return [];
    });
    await mount();
    expect(saveBtn().disabled).toBe(true);
    act(() => saveBtn().click());
    expect(invoke).not.toHaveBeenCalledWith('lib_set_tags', expect.anything());
  });

  it('saves the loaded tags together with the new one', async () => {
    invoke.mockImplementation(async (cmd: string) =>
      cmd === 'lib_track_tags' ? ['chill'] : cmd === 'lib_tags' ? [] : undefined
    );
    await mount();
    expect(saveBtn().disabled).toBe(false);
    const input = document.querySelector<HTMLInputElement>('.lib-input')!;
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;
    act(() => {
      setValue.call(input, 'night');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await act(async () => saveBtn().click());
    expect(invoke).toHaveBeenCalledWith(
      'lib_set_tags',
      expect.objectContaining({ tags: ['chill', 'night'] })
    );
  });
});
