import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, expect, it, vi } from 'vitest';
import { LANGUAGES, type Language } from '../i18n';
import {
  DEFAULT_RULE,
  genreLabels,
  GENRES,
  periodLabel,
  ruleName,
  TEMPOS,
  tempoWords,
  type SmartRule,
} from '../utils/smartRule';

const song = (id: string) => ({ id, title: id, artist: 'Band', addedAt: 0, plays: 1, tags: [] });
let cols: { id: number; name: string; folder: string; count: number; rule?: SmartRule | null }[];
let unknown: string[];
const asked: string[] = [];
let release: (() => void) | null;
let hold = false;
const saved = vi.fn();

vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (cmd: string, args: Record<string, unknown>) => {
    if (cmd === 'lib_collections') return cols;
    if (cmd === 'lib_query') return [song('known')];
    if (cmd === 'lib_smart_pending') return unknown.map(song);
    if (cmd === 'track_feel') {
      asked.push(args.id as string);
      if (hold) await new Promise<void>((r) => (release = r));
      unknown = unknown.filter((x) => x !== args.id);
      return { bpm: 130, genre: null };
    }
    if (cmd === 'lib_collection_save') {
      saved(args);
      cols = [
        { id: 7, name: args.name as string, folder: '', count: 0, rule: args.rule as SmartRule },
      ];
      return 7;
    }
    return [];
  },
}));

const { LocalLibrary } = await import('../components/LocalLibrary');
const { listCollections } = await import('../api/library');

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
});

let root: Root;
const open = async () => {
  root = createRoot(document.body.appendChild(document.createElement('div')));
  await act(async () =>
    root.render(<LocalLibrary lang="en" onClose={() => undefined} onPlay={() => undefined} />)
  );
};
const button = (text: string) =>
  [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === text)!;
const click = (b: HTMLElement) => act(async () => b.click());
afterEach(() => {
  act(() => root?.unmount());
  asked.length = 0;
  hold = false;
});

it('names genres and tempos in every language', () => {
  for (const { code } of LANGUAGES) {
    expect(genreLabels(code), code).toHaveLength(GENRES.length);
    expect(tempoWords(code), code).toHaveLength(TEMPOS.length);
  }
  const rule: SmartRule = { ...DEFAULT_RULE, days: 90, bpm: [120, 150], genre: 'Rock' };
  expect(ruleName(rule, 'en')).toBe('Most played · 3 months · Fast · Rock');
  expect(ruleName({ ...DEFAULT_RULE, days: 0 }, 'pl')).toBe('Najczęściej grane');
  expect(periodLabel(365, 'pl' as Language)).toBe('1 rok');
});

it('keeps smart playlists out of the places that add songs', async () => {
  cols = [
    { id: 1, name: 'Mix', folder: '', count: 3 },
    { id: 2, name: 'Fast', folder: '', count: 0, rule: DEFAULT_RULE },
  ];
  expect((await listCollections()).map((c) => c.id)).toEqual([1]);
});

it('checks the songs of a rule it has just saved', async () => {
  cols = [];
  unknown = ['a', 'b'];
  await open();
  await click(button('New smart playlist'));
  const dialog = document.querySelector('[data-testid=smart-dialog]')!;
  await click(dialog.querySelector<HTMLElement>('[aria-label=Tempo]')!);
  const fast = [...dialog.querySelectorAll<HTMLElement>('[role=option]')].find((o) =>
    o.textContent?.startsWith('Fast')
  )!;
  await click(fast);
  await act(async () => dialog.querySelector('form')!.requestSubmit());
  expect(saved.mock.calls[0][0]).toMatchObject({
    name: 'Most played · 1 month · Fast',
    rule: { pick: 'most', days: 30, bpm: [120, 150], genre: null, limit: 50 },
  });
  expect(asked).toEqual(['a', 'b']);
  expect(document.querySelector('.smart-pending')).toBeNull();
  // utwór z reguły nie ma przycisku „Usuń z kolekcji”
  expect(document.querySelector('[aria-label="Remove from collection"]')).toBeNull();
});

it('waits for a click on an older rule and stops when asked', async () => {
  cols = [
    { id: 2, name: 'Fast', folder: '', count: 0, rule: { ...DEFAULT_RULE, bpm: [120, 150] } },
  ];
  unknown = ['a', 'b', 'c', 'd', 'e'];
  hold = true;
  await open();
  await click(button('Fast'));
  expect(asked).toEqual([]);
  expect(document.querySelector('.smart-pending')!.textContent).toContain('5');
  await click(button('Check'));
  expect(asked).toHaveLength(3);
  await click(button('Stop'));
  await act(async () => release!());
  expect(asked).toHaveLength(3);
  expect(button('Check')).toBeTruthy();
});
