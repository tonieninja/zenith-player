import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { WindowedList } from '../components/ui/WindowedList';

const ROW = 50;
let resized: (() => void)[] = [];
// wysokości listy w chwilach odczytu układu, bo wtedy przeglądarka przycina przewinięcie do treści
const heights: number[] = [];
const total = (list: Element) =>
  [...list.children].reduce((h, e) => h + (e as HTMLElement).offsetHeight, 0);

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  resized = [];
  vi.stubGlobal(
    'ResizeObserver',
    class {
      constructor(cb: () => void) {
        resized.push(cb);
      }
      observe() {}
      disconnect() {}
    }
  );
  // jsdom nie liczy układu: każdy wiersz ma 50 px, a odstępnik tyle, ile mu wpisano
  vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockImplementation(function (
    this: HTMLElement
  ) {
    return this.style.height ? parseFloat(this.style.height) : ROW;
  });
  vi.spyOn(HTMLElement.prototype, 'offsetTop', 'get').mockImplementation(function (
    this: HTMLElement
  ) {
    heights.push(total(this.parentElement!));
    let top = 0;
    for (let e = this.previousElementSibling; e; e = e.previousElementSibling)
      top += (e as HTMLElement).offsetHeight;
    return top;
  });
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  document.body.innerHTML = '';
});

it('never gets shorter while more rows load', async () => {
  const box = document.body.appendChild(document.createElement('div'));
  box.style.overflowY = 'auto';
  const root = createRoot(box);
  const measure = () => total(box.firstElementChild!);
  const show = (count: number) =>
    act(async () =>
      root.render(
        <WindowedList className="list" count={count} renderRow={(i) => <p key={i}>{i}</p>} />
      )
    );
  await show(140);
  for (const count of [160, 180, 200]) {
    const before = measure();
    heights.length = 0;
    await show(count);
    // zmiana rozmiaru przed kolejną klatką, po niej następny render z jeszcze niezmierzoną listą
    resized.forEach((cb) => cb());
    await show(count + 1);
    expect(Math.min(...heights)).toBeGreaterThanOrEqual(before);
    expect(measure()).toBe((count + 1) * ROW);
  }
  expect(box.querySelectorAll('p').length).toBeLessThan(100);
  act(() => root.unmount());
});
