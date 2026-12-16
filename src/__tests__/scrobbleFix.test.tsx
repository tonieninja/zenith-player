import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';

const invoke = vi.fn((..._a: unknown[]): Promise<unknown> =>
  Promise.resolve({ artist: 'Rammstein', track: 'Sonne', album: '' })
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

import { OtherPlayers } from '../components/plugins/OtherPlayers';
import { ScrobbleFixDialog } from '../components/ScrobbleFixDialog';
import { translations } from '../i18n';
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

it('lists apps that play now and keeps a chosen one after it closes', async () => {
  invoke.mockResolvedValue([{ app: 'spotify.exe', name: 'Spotify', title: 'Sonne', artist: 'R' }]);
  const host = document.body.appendChild(document.createElement('div'));
  let root = createRoot(host);
  const show = () => act(async () => root.render(<OtherPlayers t={translations.en} />));
  await show();
  expect(host.textContent).toContain('R – Sonne');
  await act(async () => host.querySelector('button')!.click());
  expect(localStorage.getItem('zenith_scrobble_apps')).toBe('{"spotify.exe":"Spotify"}');
  act(() => root.unmount());
  invoke.mockResolvedValue([]);
  root = createRoot(host);
  await show();
  expect(host.querySelector('button')!.getAttribute('aria-checked')).toBe('true');
  await act(async () => host.querySelector('button')!.click());
  expect(localStorage.getItem('zenith_scrobble_apps')).toBe('{}');
  expect(host.textContent).toContain(translations.en.scrobbleOthersEmpty);
  act(() => root.unmount());
});
