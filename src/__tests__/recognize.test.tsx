import { act, createRef } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';

const invoke = vi.hoisted(() => vi.fn(async () => null));
const pushToast = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => undefined }));
vi.mock('../components/Toast', () => ({ pushToast }));
vi.mock('../components/LocalFilesSetting', () => ({ addLocalFolders: vi.fn() }));

import { useMusicLinks } from '../app/useMusicLinks';
import { SearchBox, type SearchBoxHandle } from '../components/search/SearchBox';
import { translations } from '../i18n';

const t = translations.en;
const onSearch = vi.fn();
const box = createRef<SearchBoxHandle>();
const input = createRef<HTMLInputElement>();
let links: ReturnType<typeof useMusicLinks>;

function Bar() {
  links = useMusicLinks({
    library: {},
    dialogs: {},
    searchBoxRef: box,
  } as unknown as Parameters<typeof useMusicLinks>[0]);
  return (
    <SearchBox
      lang="en"
      t={t}
      inputRef={input}
      handleRef={box}
      onSearch={onSearch}
      onPick={vi.fn()}
      onLink={vi.fn()}
      onPalette={vi.fn()}
      hearing={links.hearing}
    />
  );
}

it('listens from the search bar and searches for what it recognized', async () => {
  const el = document.body.appendChild(document.createElement('div'));
  const root = createRoot(el);
  await act(async () => root.render(<Bar />));
  const button = el.querySelector<HTMLElement>('[data-testid=recognize]')!;
  await act(async () => button.click());
  expect(invoke).toHaveBeenCalledWith('recognize_toggle');

  const tell = (state: Parameters<typeof links.recognizedRef.current>[0]) =>
    act(async () => links.recognizedRef.current(state));
  await tell({ on: true });
  expect(button.getAttribute('aria-pressed')).toBe('true');
  await tell({ on: false, error: 'recSilence' });
  expect(button.getAttribute('aria-pressed')).toBe('false');
  expect(pushToast).toHaveBeenLastCalledWith(t.recSilence, 'error');
  expect(onSearch).not.toHaveBeenCalled();

  await tell({ on: false, found: { title: 'Song $&', artist: 'Band' } });
  expect(pushToast).toHaveBeenLastCalledWith('Recognized: Band – Song $&', 'success');
  expect(onSearch).toHaveBeenCalledWith('Song $& Band');
  expect(input.current!.value).toBe('Song $& Band');
  await act(async () => root.unmount());
});
