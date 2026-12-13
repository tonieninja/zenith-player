import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { useRef } from 'react';
import { createPortal } from 'react-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useReorder } from '../hooks/useReorder';

const moved = vi.fn();
const opened = vi.fn();

function List({ n }: { n: number }) {
  const ref = useRef<HTMLDivElement | null>(null);
  const { grab, rowClass } = useReorder(ref, n, moved);
  return (
    <div ref={ref}>
      {Array.from({ length: n }, (_, i) => (
        <div
          key={i}
          data-reorder={i}
          className={rowClass(i)}
          onClick={() => opened(i)}
          {...grab(i)}
        >
          <button type="button">menu</button>
          {i === 0 && createPortal(<li id="far">item</li>, document.body)}
        </div>
      ))}
    </div>
  );
}

describe('reordering rows with the pointer', () => {
  let root: Root;
  let box: HTMLDivElement;
  const rows = () => [...box.querySelectorAll<HTMLElement>('[data-reorder]')];
  const fire = (el: Element, type: string, y: number) =>
    act(() => {
      const e = new MouseEvent(type, { bubbles: true, clientY: y, button: 0 });
      Object.assign(e, { pointerId: 1 });
      el.dispatchEvent(e);
    });

  beforeEach(() => {
    moved.mockClear();
    opened.mockClear();
    // wiersz po 20 px, więc granice wypadają w połowie: 10, 30, 50, 70
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (
      this: HTMLElement
    ) {
      const i = Number(this.dataset.reorder ?? 0);
      return { top: i * 20, height: 20, bottom: i * 20 + 20 } as DOMRect;
    });
    box = document.createElement('div');
    document.body.append(box);
    root = createRoot(box);
    act(() => root.render(<List n={4} />));
  });
  afterEach(() => {
    act(() => root.unmount());
    box.remove();
    vi.restoreAllMocks();
  });

  it('drops a row where the line shows and swallows the click after it', () => {
    const [first] = rows();
    fire(first, 'pointerdown', 5);
    fire(first, 'pointermove', 45);
    expect(rows().map((r) => r.className)).toEqual(['is-dragging', '', 'drop-before', '']);
    fire(first, 'pointerup', 45);
    fire(first, 'click', 45);
    expect(moved).toHaveBeenCalledWith(0, 1);
    expect(opened).not.toHaveBeenCalled();
    expect(rows().some((r) => r.className)).toBe(false);
  });

  it('reaches the end of the list', () => {
    const [first] = rows();
    fire(first, 'pointerdown', 5);
    fire(first, 'pointermove', 79);
    expect(rows()[3].className).toBe('drop-after');
    fire(first, 'pointerup', 79);
    expect(moved).toHaveBeenCalledWith(0, 3);
  });

  it('leaves a plain click and the buttons inside alone', () => {
    const [first] = rows();
    fire(first, 'pointerdown', 5);
    fire(first, 'pointermove', 7);
    fire(first, 'pointerup', 7);
    fire(first, 'click', 7);
    expect(opened).toHaveBeenCalledWith(0);
    for (const button of [first.querySelector('button')!, document.querySelector('#far')!]) {
      fire(button, 'pointerdown', 5);
      fire(button, 'pointermove', 65);
      fire(button, 'pointerup', 65);
    }
    expect(moved).not.toHaveBeenCalled();
  });
});
