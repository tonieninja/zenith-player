import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';

const comment = (id: string, over = {}) => ({
  id,
  author: `@${id}`,
  avatar: '',
  text: id,
  when: '',
  likes: '0',
  replies: '',
  thread: null,
  pinned: false,
  byCreator: false,
  ...over,
});
const page = (over = {}) => ({
  count: null,
  sorts: [],
  comments: [],
  next: null,
  note: null,
  ...over,
});
const asked: (string | null)[] = [];
let answer: (token: string | null) => unknown;
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (_: string, args: { token: string | null }) => {
    asked.push(args.token);
    return answer(args.token);
  },
}));

const { Comments } = await import('../components/player/Comments');

let seen: (() => void) | null = null;
beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.stubGlobal(
    'IntersectionObserver',
    class {
      constructor(cb: (e: { isIntersecting: boolean }[]) => void) {
        seen = () => cb([{ isIntersecting: true }]);
      }
      observe() {}
      disconnect() {
        seen = null;
      }
    }
  );
});

let root: Root;
const onSeek = vi.fn();
const open = async (id = 'dQw4w9WgXcQ') => {
  root = createRoot(document.body.appendChild(document.createElement('div')));
  await act(async () => root.render(<Comments id={id} lang="en" duration={200} onSeek={onSeek} />));
};
const button = (text: string) =>
  [...document.querySelectorAll('button')].find((b) => b.textContent === text)!;
const click = (text: string) => act(async () => button(text).click());
const authors = () => [...document.querySelectorAll('.comment strong')].map((e) => e.textContent);

beforeEach(() => {
  asked.length = 0;
  onSeek.mockReset();
});
afterEach(() => act(() => root.unmount()));

it('loads further pages, the other order and replies', async () => {
  answer = (token) =>
    ({
      null: page({
        count: '3 comments',
        sorts: ['top', 'new'],
        comments: [comment('a', { thread: 'ra', replies: '2' })],
        next: 'p2',
      }),
      p2: page({ comments: [comment('b')] }),
      ra: page({ comments: [comment('a1')], next: 'ra2' }),
      ra2: page({ comments: [comment('a2')] }),
      new: page({ count: '3 comments', sorts: ['top', 'new'], comments: [comment('c')] }),
    })[String(token)];
  await open();
  await act(async () => seen!());
  expect(authors()).toEqual(['@a', '@b']);
  expect(document.querySelector('.comments-top span')!.textContent).toBe('3 comments');
  await click('Replies: 2');
  await click('More replies');
  expect(authors()).toEqual(['@a', '@a1', '@a2', '@b']);
  await click('Hide replies');
  expect(authors()).toEqual(['@a', '@b']);
  await click('Newest');
  expect(authors()).toEqual(['@c']);
  expect(asked).toEqual([null, 'p2', 'ra', 'ra2', 'new']);
});

it('turns a time into a jump only when the song is that long', async () => {
  answer = () => page({ comments: [comment('a', { text: 'best part 1:05, not 9:59 or 1:2' })] });
  await open();
  const times = [...document.querySelectorAll('.comment-time')].map((b) => b.textContent);
  expect(times).toEqual(['1:05']);
  await click('1:05');
  expect(onSeek).toHaveBeenCalledWith(65);
  expect(document.querySelector('.comment-text')!.textContent).toBe(
    'best part 1:05, not 9:59 or 1:2'
  );
});

it('says why there is nothing and lets you try again', async () => {
  answer = () => page({ note: 'Comments are turned off.' });
  await open();
  expect(document.body.textContent).toContain('Comments are turned off.');
  act(() => root.unmount());
  answer = () => Promise.reject(new Error('no connection'));
  await open();
  answer = () => page({ comments: [comment('a')] });
  await click('Try again');
  expect(authors()).toEqual(['@a']);
  act(() => root.unmount());
  asked.length = 0;
  await open('Z-vaCfBW3xL');
  expect(document.body.textContent).toContain('This song has no comments.');
  expect(asked).toEqual([]);
});
