import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { useSwipe } from '../hooks/useSwipe';

const on = { left: vi.fn(), right: vi.fn(), up: vi.fn(), down: vi.fn() };
let root: Root;
const Box = () => <div id="box" {...useSwipe(on)} />;

const swipe = async (dx: number, dy: number, init = {}) => {
  const fire = (type: string, x: number, y: number) =>
    act(async () => {
      const e = new MouseEvent(type, { bubbles: true, clientX: x, clientY: y });
      Object.assign(e, { pointerId: 1, pointerType: 'touch', isPrimary: true, ...init });
      document.getElementById('box')!.dispatchEvent(e);
    });
  await fire('pointerdown', 200, 200);
  await fire('pointerup', 200 + dx, 200 + dy);
};
const called = () => Object.entries(on).flatMap(([k, f]) => f.mock.calls.map(() => k));

beforeEach(async () => {
  Object.values(on).forEach((f) => f.mockClear());
  root = createRoot(document.body.appendChild(document.createElement('div')));
  await act(async () => root.render(<Box />));
});
afterEach(() => act(async () => root.unmount()));

it('a finger moved far enough in one direction runs its action', async () => {
  await swipe(-80, 10);
  await swipe(80, -10);
  await swipe(5, -90);
  await swipe(0, 90);
  expect(called()).toEqual(['left', 'right', 'up', 'down']);
});

it('a short, slanted, mouse or second-finger move does nothing', async () => {
  await swipe(-30, 0);
  await swipe(-80, 70);
  await swipe(-80, 0, { pointerType: 'mouse' });
  await swipe(-80, 0, { isPrimary: false });
  expect(called()).toEqual([]);
});
