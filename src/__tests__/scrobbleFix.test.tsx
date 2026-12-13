import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const invoke = vi.fn((..._a: unknown[]) =>
  Promise.resolve({ artist: 'Rammstein', track: 'Sonne', album: '' })
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

import { ScrobbleFixDialog } from '../components/ScrobbleFixDialog';
import { getScrobbleFix, saveScrobbleFix } from '../plugins/scrobbleData';
import type { Track } from '../api/youtube';

it('keeps only filled fields and forgets an empty correction', () => {
  saveScrobbleFix('a', { artist: ' Own ', track: '  ' });
  expect(getScrobbleFix('a')).toEqual({ artist: 'Own' });
  saveScrobbleFix('a', { artist: '' });
  expect(localStorage.getItem('zenith_scrobble_fixes')).toBe('{}');
  localStorage.setItem('zenith_scrobble_fixes', '[1]');
  expect(getScrobbleFix('a')).toEqual({});
});

it('shows what goes out on its own and saves what was typed instead', async () => {
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const onClose = vi.fn();
  const track = { id: 'b', title: 'Rammstein - Sonne', artist: 'Lyrics4U' } as Track;
  await act(async () =>
    root.render(<ScrobbleFixDialog lang="en" track={track} onClose={onClose} />)
  );
  const box = document.querySelector('[data-testid="scrobble-fix"]')!;
  const [title, artist] = box.querySelectorAll('input');
  expect([title.placeholder, artist.placeholder, title.value]).toEqual(['Sonne', 'Rammstein', '']);
  act(() => {
    const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;
    set.call(title, 'Sonne (Demo)');
    title.dispatchEvent(new Event('input', { bubbles: true }));
  });
  act(() => box.querySelector<HTMLButtonElement>('[type="submit"]')!.click());
  expect(getScrobbleFix('b')).toEqual({ track: 'Sonne (Demo)' });
  expect(onClose).toHaveBeenCalled();
  act(() => root.unmount());
});
