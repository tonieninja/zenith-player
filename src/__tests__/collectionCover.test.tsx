import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it, vi } from 'vitest';
import type { Track } from '../api/youtube';
import { CollectionView } from '../components/feed/CollectionView';
import { translations } from '../i18n';
import { letterCover } from '../utils/covers';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const song: Track = {
  id: 'abcdefghijk',
  type: 'track',
  title: 'Song',
  artist: 'Artist',
  cover: 'https://lh3.googleusercontent.com/song=w226-h226',
  coverLarge: 'https://lh3.googleusercontent.com/song=w544-h544',
};

function heroCover(collection: Track): string | null {
  const host = document.createElement('div');
  const root = createRoot(host);
  act(() =>
    root.render(
      <CollectionView
        collection={collection}
        kind="Playlist"
        allItems={[song]}
        items={[song]}
        keep={() => true}
        album={false}
        onItemClick={() => undefined}
        onPlay={() => undefined}
        onSave={async () => undefined}
        onQueue={() => undefined}
        onRadio={() => undefined}
        t={translations.en}
      />
    )
  );
  const src = host.querySelector('.collection-cover')?.getAttribute('src') ?? null;
  act(() => root.unmount());
  return src;
}

describe('collection page cover', () => {
  it('shows the first song cover instead of the letter placeholder of a playlist from search', () => {
    const plain = { id: 'VLPLx', type: 'playlist', title: 'Mix', artist: '' } as const;
    expect(heroCover({ ...plain, cover: letterCover('Mix') })).toBe(song.coverLarge);
    expect(heroCover({ ...plain, cover: '' })).toBe(song.coverLarge);
    const own = 'https://lh3.googleusercontent.com/own=w544-h544';
    expect(heroCover({ ...plain, cover: own, coverLarge: own })).toBe(own);
  });
});

describe('search and sort on a collection page', () => {
  it('filters rows, plays the whole list from a clicked song and keeps the view for the way back', () => {
    const songs = ['Beta', 'Alpha', 'Gamma'].map((title, i) => ({
      ...song,
      id: `song${i}`,
      title,
    }));
    const onItemClick = vi.fn();
    const onPlay = vi.fn();
    const open = () => {
      const host = document.createElement('div');
      document.body.appendChild(host);
      const root = createRoot(host);
      act(() =>
        root.render(
          <CollectionView
            collection={{ id: 'VLPLsort', type: 'playlist', title: 'Mix', artist: '', cover: '' }}
            kind="Playlist"
            allItems={songs}
            items={songs}
            keep={() => true}
            album={false}
            onItemClick={onItemClick}
            onPlay={onPlay}
            onSave={async () => undefined}
            onQueue={() => undefined}
            onRadio={() => undefined}
            t={translations.en}
          />
        )
      );
      const titles = () =>
        [...host.querySelectorAll('.collection-row .search-result-title')].map(
          (e) => e.textContent
        );
      const click = (sel: string) => act(() => host.querySelector<HTMLElement>(sel)!.click());
      return { host, root, titles, click };
    };
    let page = open();
    page.click('.collection-tools [role="combobox"], .collection-tools .zen-select-trigger');
    act(() =>
      [...page.host.querySelectorAll<HTMLElement>('[role="option"]')]
        .find((o) => o.textContent?.includes('Title'))!
        .click()
    );
    expect(page.titles()).toEqual(['Alpha', 'Beta', 'Gamma']);
    const input = page.host.querySelector<HTMLInputElement>('input[data-find]')!;
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, 'bet');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(page.titles()).toEqual(['Beta']);
    page.click('.collection-row');
    expect(onItemClick.mock.calls[0][2].map((x: Track) => x.title)).toEqual([
      'Alpha',
      'Beta',
      'Gamma',
    ]);
    page.click('.artist-play-all');
    expect(onPlay).toHaveBeenCalledWith('all', [songs[0]]);
    act(() => page.root.unmount());
    page = open();
    expect(page.titles()).toEqual(['Beta']);
    act(() => page.root.unmount());
  });
});
