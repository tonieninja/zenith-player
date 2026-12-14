import { act, createRef, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';

let heard: Record<string, object[]> = {};
let suggest: (input: string) => Promise<unknown> = async () => null;
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async (cmd: string, args: { input?: string; query?: string }) => {
    if (cmd === 'ytm_suggestions') return suggest(args.input ?? '');
    return cmd === 'db_known' ? (heard[args.query ?? ''] ?? []) : null;
  }),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}), emit: vi.fn() }));

const { Select } = await import('../components/ui/Select');
const { SearchBox } = await import('../components/search/SearchBox');
const { translations } = await import('../i18n');

let host: HTMLDivElement;
let root: Root;
beforeAll(() => {
  Element.prototype.scrollIntoView = () => {};
});
beforeEach(() => {
  host = document.createElement('div');
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  vi.useRealTimers();
});

const key = (el: Element, k: string) =>
  act(async () => {
    el.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));
  });

it('keeps the keyboard highlight when the parent re-renders and closes on Tab', async () => {
  let rerender = () => {};
  function Parent() {
    const [, setN] = useState(0);
    rerender = () => setN((n) => n + 1);
    return (
      <Select
        value="a"
        ariaLabel="Pick"
        options={['a', 'b', 'c'].map((v) => ({ value: v, label: v.toUpperCase() }))}
        onChange={() => {}}
      />
    );
  }
  await act(async () => root.render(<Parent />));
  const trigger = host.querySelector<HTMLButtonElement>('.zen-select-trigger')!;
  await act(async () => trigger.click());
  await key(trigger, 'ArrowDown');
  const active = () => host.querySelector('.zen-select-option.active')?.textContent;
  expect(active()).toBe('B');
  await act(async () => rerender());
  expect(active()).toBe('B');
  await key(trigger, 'Tab');
  expect(host.querySelector('[role="listbox"]')).toBeNull();
});

it('a letter in an open list jumps to the next option that starts with it', async () => {
  const options = ['Peru', 'Poland', 'Portugal', 'Spain'].map((v) => ({ value: v, label: v }));
  const picked = vi.fn();
  const heard = vi.fn();
  window.addEventListener('keydown', heard);
  await act(async () =>
    root.render(<Select value="Spain" ariaLabel="Country" options={options} onChange={picked} />)
  );
  const trigger = host.querySelector<HTMLButtonElement>('.zen-select-trigger')!;
  await act(async () => trigger.click());
  for (const k of ['p', 'p']) await key(trigger, k);
  expect(host.querySelector('.zen-select-option.active')?.textContent).toBe('Poland');
  expect(heard).not.toHaveBeenCalled();
  await key(trigger, 'Enter');
  expect(picked).toHaveBeenCalledWith('Poland');
  window.removeEventListener('keydown', heard);
});

it('drops suggestions that belong to another query', async () => {
  vi.useFakeTimers();
  const answers: Record<string, string[]> = {
    abba: ['abba gold', 'abba waterloo'],
    mettalica: ['metallica'],
  };
  suggest = async (input) =>
    answers[input]
      ? {
          texts: answers[input].map((query) => ({ query, runs: [{ text: query }] })),
          items: [],
        }
      : new Promise(() => {});
  const input = createRef<HTMLInputElement>();
  await act(async () =>
    root.render(
      <SearchBox
        lang="en"
        t={translations.en}
        inputRef={input}
        handleRef={null}
        onSearch={() => {}}
        onPick={() => {}}
        onLink={() => {}}
        onPalette={() => {}}
        hearing={false}
      />
    )
  );
  const type = (v: string) =>
    act(async () => {
      const el = input.current!;
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(el, v);
      el.dispatchEvent(new Event('input', { bubbles: true }));
      await vi.advanceTimersByTimeAsync(200);
    });
  const rows = () => [...host.querySelectorAll('.search-suggest-row')].map((r) => r.textContent);
  await act(async () => input.current!.focus());
  await type('abba');
  expect(rows()).toEqual(['abba gold', 'abba waterloo']);
  await type('abba g');
  expect(rows()).toEqual(['abba gold']);
  await type('metallica');
  expect(rows()).toEqual([]);
  // poprawiona literówka nie zaczyna się od wpisanego tekstu
  await type('mettalica');
  expect(rows()).toEqual(['metallica']);
  // własna muzyka stoi pierwsza i nie czeka na YouTube
  const song = { id: 'a', type: 'track', title: 'Queen of Hearts', artist: 'Band', cover: '' };
  heard = { que: [song] };
  await type('que');
  expect(rows()).toEqual([`Queen of Hearts${translations.en.searchOwn} • Band`]);
});
