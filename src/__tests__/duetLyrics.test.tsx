import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { SyncedLyricsRail } from '../components/SyncedLyricsRail';

it('puts the second singer on the right and keeps backing vocals on their own line', () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  HTMLElement.prototype.scrollTo = () => {};
  const el = document.createElement('div');
  const root = createRoot(el);
  const synced = [
    { time: 0, text: 'made up one', bg: '(ooh)' },
    { time: 2, text: 'made up two', right: true },
  ];
  act(() => root.render(<SyncedLyricsRail synced={synced} idx={1} />));
  const rows = [...el.querySelectorAll('.lyric-row')];
  expect(rows.map((r) => r.classList.contains('is-right'))).toEqual([false, true]);
  expect(rows[0].querySelector('.lyric-row-bg')?.textContent).toBe('(ooh)');
  expect(rows[0].querySelector('.lyric-row-text')?.textContent).toBe('made up one');
  expect(rows[1].querySelector('.lyric-karaoke')).not.toBeNull();
  act(() => root.unmount());
});
