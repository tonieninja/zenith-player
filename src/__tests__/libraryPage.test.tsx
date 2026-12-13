import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';
import type { Track } from '../api/youtube';
import type { SmartRule } from '../utils/smartRule';

interface Col {
  id: number;
  name: string;
  folder: string;
  count: number;
  rule?: SmartRule | null;
}
/** Zaznaczyć da się tylko wiersz z id filmu albo pliku, stąd jedenaście znaków. */
const vid = (name: string) => name.padEnd(11, '_');
const song = (name: string) => ({
  id: vid(name),
  title: name,
  artist: 'Band',
  plays: 1,
  tags: ['night'],
});
let cols: Col[];
let rows: ReturnType<typeof song>[];
let files: { id: string; title: string; size: number }[];
let unknown: string[];
let hold: Promise<void> | null;
let signedIn = false;
let uploaded: Track[] = [];
const calls: [string, Record<string, unknown>][] = [];
const called = (cmd: string) => calls.filter(([c]) => c === cmd).map(([, a]) => a);

vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
    calls.push([cmd, args]);
    if (cmd === 'lib_collections') return cols;
    if (cmd === 'lib_tags') return [{ tag: 'night', count: 1 }];
    if (cmd === 'lib_query') {
      const { limit } = args.query as { limit: number | null };
      return rows.slice(0, limit ?? undefined);
    }
    if (cmd === 'lib_collection_remove') rows = rows.filter((x) => x.id !== args.videoId);
    if (cmd === 'lib_collection_save') {
      const id = (args.id as number | null) ?? 7;
      cols = [...cols.filter((c) => c.id !== id), { ...(args as unknown as Col), id, folder: '' }];
      return id;
    }
    if (cmd === 'lib_smart_pending') return unknown.map(song);
    if (cmd === 'track_feel') {
      await hold;
      unknown = unknown.filter((x) => vid(x) !== args.id);
      return { bpm: 130, genre: null };
    }
    if (cmd === 'downloads_list') return files;
    if (cmd === 'downloads_delete') files = files.filter((f) => f.id !== args.id);
    if (cmd === 'ytm_signed_in') return signedIn;
    if (cmd === 'ytm_browse_page') {
      const items =
        signedIn && args.browseId === 'FEmusic_library_privately_owned_tracks' ? uploaded : [];
      return { sections: [{ title: 'Section', items }], next: null, chips: [] };
    }
    if (cmd === 'db_recent') return [{ ...song('heard'), type: 'track', cover: '' }];
    return [];
  },
}));
const heard = new Map<string, (e: { payload: unknown }) => void>();
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, cb: (e: { payload: unknown }) => void) => {
    heard.set(name, cb);
    return () => undefined;
  },
}));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({}) }));
vi.mock('../components/LocalFilesSetting', () => ({ LocalFilesSetting: () => null }));

const { refreshShelf } = await import('../api/library');
const { uploadSummary } = await import('../api/uploads');
const { useDialogs } = await import('../app/useDialogs');
const { useFavoritesSave } = await import('../app/useFavoritesSave');
const { useFeedState } = await import('../app/useFeedState');
const { useLibrary } = await import('../app/useLibrary');
const { useLibraryState } = await import('../app/useLibraryState');
const { useNavigation } = await import('../app/useNavigation');
const { useOpenedCollection } = await import('../app/useOpenedCollection');
const { useShownFeeds } = await import('../app/useShownFeeds');
const { useTrackFilter } = await import('../app/useTrackFilter');
const { LibraryView } = await import('../views/LibraryView');
const { translations } = await import('../i18n');
const { setListActions } = await import('../utils/listActions');
const { loadFolders, playlistShelf } = await import('../utils/playlists');
const { DEFAULT_RULE } = await import('../utils/smartRule');

const t = translations.en;
const noop = () => undefined;
const handleItemClick = vi.fn();
const rate = vi.fn();
let actions: ReturnType<typeof useLibrary>;
let nav: ReturnType<typeof useNavigation>;
let library: ReturnType<typeof useLibraryState>;
let dialogs: ReturnType<typeof useDialogs>;

// prawdziwe haki Biblioteki; reszta aplikacji jest tu nieistotna
function Page() {
  const feeds = useFeedState();
  dialogs = useDialogs();
  library = useLibraryState();
  nav = useNavigation({
    feeds,
    library,
    searchBoxRef: { current: null },
    lyricsState: { activeLyricLineRef: { current: 0 } },
  } as unknown as Parameters<typeof useNavigation>[0]);
  const libraryActions = useLibrary({ library, lang: 'en', nav });
  actions = libraryActions;
  useFavoritesSave({ library, t });
  const filter = useTrackFilter({ pluginStates: {} });
  const common = {
    feeds,
    library,
    lang: 'en',
    t,
    filter,
    nav,
    plShelf: playlistShelf.useValue(),
    player: { currentTrack: null, setShuffleOn: noop },
    playItems: { handleItemClick },
    applyTrackRating: rate,
    trackActions: {},
    loadLibrary: libraryActions.loadLibrary,
    askUploads: dialogs.setUploadsAsk,
    libraryActions,
    dialogs,
    account: {},
    queueView: {},
  };
  const shown = useShownFeeds(common as unknown as Parameters<typeof useShownFeeds>[0]);
  const opened = useOpenedCollection(
    common as unknown as Parameters<typeof useOpenedCollection>[0]
  );
  const props = { ...common, shown, opened, openPin: noop };
  return <LibraryView {...(props as unknown as Parameters<typeof LibraryView>[0])} />;
}

let root: Root;
let el: HTMLElement;
// zapis, ponowny odczyt półki i odczyt listy to trzy osobne przerysowania
const settle = async () => {
  for (let i = 0; i < 4; i++)
    await act(async () => void (await new Promise((r) => setTimeout(r, 0))));
};
const button = (text: string) =>
  [...document.querySelectorAll<HTMLElement>('button, [role=menuitem]')].find((b) =>
    [b.textContent?.trim(), b.getAttribute('aria-label')].includes(text)
  )!;
const click = async (b: HTMLElement) => {
  await act(async () => b.click());
  await settle();
};
const titles = () =>
  [...el.querySelectorAll('.collection-view .search-result-title')].map((x) => x.textContent);
const pickFirst = () =>
  act(async () => {
    const ctrl = new MouseEvent('click', { bubbles: true, ctrlKey: true });
    el.querySelector('.collection-view .search-result-title')!.dispatchEvent(ctrl);
  });
const go = async (...to: Parameters<typeof nav.openLibrary>) => {
  await act(async () => nav.openLibrary(...to));
  await settle();
};

beforeAll(() => {
  Element.prototype.scrollTo = noop;
  Element.prototype.scrollIntoView = noop;
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
});
beforeEach(async () => {
  localStorage.clear();
  playlistShelf.set(loadFolders());
  cols = [{ id: 5, name: 'Rain', folder: '', count: 2 }];
  rows = [song('b'), song('a')];
  files = [];
  unknown = [];
  hold = null;
  signedIn = false;
  setListActions({ t, enqueue: noop, targets: [] });
  el = document.body.appendChild(document.createElement('div'));
  root = createRoot(el);
  await act(async () => root.render(<Page />));
  await act(refreshShelf);
  calls.length = 0;
});
afterEach(async () => {
  await act(async () => root.unmount());
  document.body.innerHTML = '';
  vi.clearAllMocks();
});

it('opens a collection as a page of its own, removes a song from it and goes back to the list', async () => {
  await go('collections');
  expect(nav.backDepth).toBe(1);
  await click(button('Rain2 tracks'));
  expect(nav.backDepth).toBe(2);
  expect(titles()).toEqual(['b', 'a']);
  expect(el.querySelector('.collection-view')!.textContent).toContain('Band • #night');
  await pickFirst();
  await click(button(t.libRemoveFromCollection));
  expect(called('lib_collection_remove')).toEqual([{ id: 5, videoId: vid('b') }]);
  expect(titles()).toEqual(['a']);
});

it('adopts old collection folders and frees them in the database', async () => {
  cols = [{ id: 5, name: 'Rain', folder: 'Work', count: 2, rule: null }];
  await act(refreshShelf);
  expect(called('lib_collection_save')).toEqual([{ id: 5, name: 'Rain', rule: null }]);
  await go('collections');
  expect([...el.querySelectorAll('.library-section-title')].map((x) => x.textContent)).toEqual([
    'Work',
    'Tags',
  ]);
});

it('plays from the whole list while only its first part has been read', async () => {
  rows = Array.from({ length: 6000 }, (_, i) => song(`v${i}`));
  await go('collections', 'all');
  expect(called('lib_query').map((a) => (a.query as { limit: number | null }).limit)).toEqual([
    200,
    null,
  ]);
  const shown = el.querySelectorAll<HTMLElement>('.collection-view .search-result-title');
  expect(shown.length).toBeLessThan(200);
  await click(shown[3]);
  const [track, , list] = handleItemClick.mock.calls[0] as [Track, string, Track[]];
  expect([track.id, list.length]).toEqual([vid('v3'), 6000]);
});

it('a collection deleted in the meantime leaves the list of collections', async () => {
  await go('collections', 'lib:9');
  expect(el.querySelector('.collection-view')).toBeNull();
  expect(button('New collection')).toBeTruthy();
});

it('checks the songs of a rule it has just saved', async () => {
  unknown = ['x', 'y'];
  await go('collections');
  await click(button('New smart playlist'));
  const dialog = document.querySelector('[data-testid=smart-dialog]')!;
  await click(dialog.querySelector<HTMLElement>('[aria-label^=Tempo]')!);
  await click(
    [...dialog.querySelectorAll<HTMLElement>('[role=option]')].find((o) =>
      o.textContent?.startsWith('Fast')
    )!
  );
  await act(async () => dialog.querySelector('form')!.requestSubmit());
  await settle();
  expect(called('lib_collection_save')[0]).toMatchObject({
    id: null,
    name: 'Most played · 1 month · Fast',
    rule: { pick: 'most', days: 30, bpm: [120, 150], genre: null, limit: 50 },
  });
  expect(called('track_feel').map((a) => a.id)).toEqual([vid('x'), vid('y')]);
  expect(library.libView).toBe('lib:7');
  expect(button('Check')).toBeUndefined();
});

it('keeps smart playlists out of the places that add songs', async () => {
  cols = [...cols, { id: 2, name: 'Quick', folder: '', count: 0, rule: DEFAULT_RULE }];
  await act(refreshShelf);
  expect(dialogs.libCollections.map((c) => c.id)).toEqual([5]);
});

it('renames and deletes an open collection from its menu', async () => {
  await go('collections', 'lib:5');
  await click(button(t.more));
  await click(button(t.libDeleteCollection));
  expect(dialogs.plEdit).toMatchObject({ mode: 'delete', pl: { id: 'lib:5', title: 'Rain' } });
});

it('waits for a click on an older rule and stops when asked', async () => {
  cols = [
    { id: 2, name: 'Quick', folder: '', count: 0, rule: { ...DEFAULT_RULE, bpm: [120, 150] } },
  ];
  unknown = ['p', 'q', 'r', 's', 'u'];
  let release = noop as () => void;
  hold = new Promise<void>((r) => (release = r));
  await act(refreshShelf);
  await go('collections', 'lib:2');
  expect(called('track_feel')).toEqual([]);
  expect(el.querySelector('.library-bar')!.textContent).toContain('5');
  await click(button('Check'));
  const started = called('track_feel').length;
  await click(button('Stop'));
  release();
  await settle();
  expect(called('track_feel')).toHaveLength(started);
  expect(button('Check')).toBeTruthy();
});

it('lists downloads with their size and deletes the picked ones from the drive', async () => {
  files = [
    { id: 'aaaaaaaaaaa', title: 'One', size: 3 * 1024 * 1024 },
    { id: 'bbbbbbbbbbb', title: 'Two', size: 1024 * 1024 },
  ];
  await go('downloads');
  expect(titles()).toEqual(['One', 'Two']);
  expect(el.querySelector('.collection-meta')!.textContent).toContain('4.0 MB');
  await pickFirst();
  await click(button(t.dlDelete));
  expect(called('downloads_delete')).toEqual([{ id: 'aaaaaaaaaaa' }]);
  expect(titles()).toEqual(['Two']);
});

it('without an account keeps history here and hides the account tabs', async () => {
  await act(async () => library.setAuthBootstrapping(false));
  await go('heard');
  expect(el.querySelector('.search-result-title')!.textContent).toBe('heard');
  expect(el.querySelector('.library-chip.active')!.textContent).toBe(t.libHistory);
  expect(button(t.libSubscriptions)).toBeUndefined();
});

it('shows favorites saved here and follows a removed heart', async () => {
  await act(async () => library.setSavedTracks([{ ...song('s'), type: 'track', cover: '' }]));
  await go('favorites');
  expect(titles()).toEqual(['s']);
  await act(async () => library.setSavedTracks([]));
  expect(el.textContent).toContain(t.favsEmptyTitle);
});

it('uploads files with a progress bar, lists them and asks before deleting one', async () => {
  signedIn = true;
  uploaded = [
    { ...song('mine'), type: 'track', cover: 'c', upload: 't_po_1' },
    { ...song('two'), type: 'track', cover: 'c', upload: 't_po_2' },
  ];
  await act(async () => {
    library.setAuthBootstrapping(false);
    library.setLibAuthed(true);
  });
  await go('uploads');
  expect(titles()).toEqual(['mine', 'two']);
  await click(button(t.upAdd));
  expect(called('uploads_add')).toEqual([{ lang: 'en' }]);
  const tell = async (payload: object) => {
    await act(async () => heard.get('uploads')!({ payload }));
    await settle();
  };
  await tell({ done: 1, total: 3, percent: 40, report: null });
  expect(el.querySelector('.uploads-bar')!.textContent).toContain('Uploading 2 of 3 · 40%');
  await click(button(t.upStop));
  expect(called('uploads_stop')).toHaveLength(1);
  const asked = called('ytm_browse_page').length;
  const report = { added: 1, known: 0, big: [], failed: [], stopped: true, expired: false };
  await tell({ done: 3, total: 3, percent: 0, report });
  expect(button(t.upAdd)).toBeTruthy();
  expect(called('ytm_browse_page').length).toBeGreaterThan(asked);

  await pickFirst();
  await click(button(t.upDelete));
  expect(called('ytm_action')).toEqual([]);
  await act(async () => actions.removeUploads(dialogs.uploadsAsk!));
  await settle();
  expect(called('ytm_action')).toMatchObject([
    { endpoint: 'music/delete_privately_owned_entity', body: { entityId: 't_po_1' } },
  ]);
  expect(titles()).toEqual(['two']);
  await go('uploadAlbums');
  expect(el.querySelector('.library-chip.active')!.textContent).toBe(t.libUploads);
});

it('sums up an upload in plain words', () => {
  const none = { added: 0, known: 0, big: [], failed: [], stopped: false, expired: false };
  expect(uploadSummary(none, t)).toBe('');
  const text = uploadSummary({ ...none, known: 2, big: ['a', 'b', 'c', 'd'] }, t);
  expect(text).toBe('Already in your account: 2. Over 300 MB: a, b, c….');
});
