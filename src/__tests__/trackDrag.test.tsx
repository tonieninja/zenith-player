import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Track } from '../api/youtube';
import { DROP_FAVORITES, useTrackDrag } from '../app/useTrackDrag';
import { useSelection } from '../hooks/useSelection';
import { translations } from '../i18n';
import { setListActions } from '../utils/listActions';
import { ctxTrackAttr } from '../utils/tracks';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }));

const song = (id: string, title: string) => ({ id, type: 'track', title, artist: 'x' }) as Track;
const songs = [song('aaaaaaaaaaa', 'One'), song('bbbbbbbbbbb', 'Two'), song('localfile0L', 'Disk')];
const online = vi.fn(async (_: Track[]) => true);
const own = vi.fn(async (_: Track[]) => true);
const like = vi.fn();
const play = vi.fn();
const folder = vi.fn();
let root: Root;
let under: Element | null = null;

function App() {
  useTrackDrag(like);
  const sel = useSelection(songs);
  return (
    <>
      <div onClickCapture={sel.onClickCapture}>
        {songs.map((s, i) => (
          <button
            key={s.id}
            id={s.id}
            data-ctx-track={ctxTrackAttr(s)}
            onClick={() => play(s.id)}
            {...sel.row(i)}
          />
        ))}
      </div>
      <aside className="sidebar">
        <div id="fav" data-drop-list={DROP_FAVORITES} />
        <div id="online" data-drop-list="VLPLonline" />
        <div id="own" data-drop-list="collection:3" />
        <div id="smart" data-drop-list="collection:9" />
        <div className="playlist-folder-head" aria-expanded="false" id="folder" onClick={folder} />
      </aside>
      <main id="page" />
    </>
  );
}

const el = (id: string) => document.getElementById(id)!;
const ghost = () => document.querySelector('.track-drag-ghost');
const fire = (on: Element, type: string, x = 0, init: MouseEventInit & { touch?: true } = {}) =>
  act(async () => {
    const e = new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, ...init });
    Object.assign(e, { pointerId: 1, pointerType: init.touch ? 'touch' : 'mouse' });
    on.dispatchEvent(e);
  });
const drag = async (from: string, to: string) => {
  await fire(el(from), 'pointerdown');
  under = el(to);
  await fire(under, 'pointermove', 40);
};
const drop = async (from: string, to: string) => {
  await drag(from, to);
  await fire(el(to), 'pointerup', 40);
};

beforeEach(async () => {
  for (const f of [online, own, like, play, folder]) f.mockClear();
  document.elementFromPoint = () => under;
  const base = { section: 's', label: 'l' };
  setListActions({
    t: translations.en,
    enqueue: vi.fn(),
    targets: [
      { ...base, key: 'VLPLonline', online: true, add: online },
      { ...base, key: 'collection:3', add: own },
    ],
  });
  root = createRoot(document.body.appendChild(document.createElement('div')));
  await act(async () => root.render(<App />));
});
afterEach(async () => {
  await act(async () => root.unmount());
  document.body.replaceChildren();
});

it('a song dropped on a list is added to it and does not start playing', async () => {
  await drag('aaaaaaaaaaa', 'own');
  expect(ghost()!.textContent).toBe('One');
  expect(el('own').className).toBe('is-drop-target');
  await fire(el('own'), 'pointerup', 40);
  expect(own.mock.calls[0][0].map((x) => x.id)).toEqual(['aaaaaaaaaaa']);
  expect(ghost()).toBeNull();
  expect(el('own').className).toBe('');

  await drag('aaaaaaaaaaa', 'bbbbbbbbbbb');
  await fire(el('aaaaaaaaaaa'), 'pointerup', 40);
  el('aaaaaaaaaaa').click();
  expect(play).not.toHaveBeenCalled();
  await new Promise((done) => setTimeout(done));
  el('aaaaaaaaaaa').click();
  expect(play).toHaveBeenCalledTimes(1);
});

it('selected songs go together, and the selection ends when they were added', async () => {
  await act(async () =>
    el('aaaaaaaaaaa').dispatchEvent(new MouseEvent('click', { bubbles: true, ctrlKey: true }))
  );
  await act(async () => el('localfile0L').click());
  await drop('localfile0L', 'online');
  // plik z dysku nie trafi na playlistę z konta
  expect(online.mock.calls[0][0].map((x) => x.id)).toEqual(['aaaaaaaaaaa']);
  expect(el('aaaaaaaaaaa').hasAttribute('aria-pressed')).toBe(false);
});

it('favorites take songs, while smart lists and the rest of the window do not', async () => {
  await drop('bbbbbbbbbbb', 'fav');
  expect(like.mock.calls[0][0][0].id).toBe('bbbbbbbbbbb');
  for (const to of ['smart', 'page']) await drop('bbbbbbbbbbb', to);
  await drop('localfile0L', 'online');
  expect(online).not.toHaveBeenCalled();
  expect(own).not.toHaveBeenCalled();
});

it('a closed folder opens under the pointer, and Escape gives up', async () => {
  vi.useFakeTimers();
  await drag('aaaaaaaaaaa', 'folder');
  await act(() => vi.advanceTimersByTimeAsync(700));
  vi.useRealTimers();
  expect(folder).toHaveBeenCalledTimes(1);
  await act(async () => void window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })));
  expect(ghost()).toBeNull();
  await fire(el('own'), 'pointerup', 40);
  expect(own).not.toHaveBeenCalled();
});

it('a short move and a touch are not a drag', async () => {
  await fire(el('aaaaaaaaaaa'), 'pointerdown');
  await fire(el('aaaaaaaaaaa'), 'pointermove', 3);
  expect(ghost()).toBeNull();
  await fire(el('aaaaaaaaaaa'), 'pointerdown', 0, { touch: true });
  await fire(el('aaaaaaaaaaa'), 'pointermove', 40, { touch: true });
  expect(ghost()).toBeNull();
});
