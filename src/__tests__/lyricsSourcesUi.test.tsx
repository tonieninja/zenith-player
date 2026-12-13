import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { LyricsSearch } from '../components/LyricsSearch';
import { LyricsSourceBar } from '../components/LyricsSourceBar';
import { LyricsSourcesSettings } from '../components/LyricsSourcesSettings';
import { LyricsTools } from '../components/LyricsTools';
import { lyricsFix, saveLyricsFix } from '../lyrics/fixes';
import { getLyricsPrefs, setLyricsPrefs } from '../lyrics/prefs';
import { getLyricsScale } from '../lyrics/scale';
import { getLyricsSyncOffset, setLyricsSyncOffset } from '../plugins/lyricsOverlay';

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});
afterEach(() => {
  setLyricsPrefs(null);
  localStorage.clear();
  document.body.innerHTML = '';
});

function mount(node: React.ReactNode) {
  const el = document.createElement('div');
  document.body.appendChild(el);
  const root = createRoot(el);
  act(() => root.render(node));
  return el;
}

const names = (el: HTMLElement) =>
  [...el.querySelectorAll('.lyrics-source-name')].map((n) => n.textContent);

describe('lyrics sources settings', () => {
  it('stars, moves and switches off sources and saves each change', () => {
    const el = mount(<LyricsSourcesSettings lang="en" />);
    const row = (id: string) =>
      [...el.querySelectorAll('.lyrics-source-row')].find((r) => r.textContent?.includes(id))!;
    act(() => row('Kugou').querySelector<HTMLElement>('.lyrics-source-star')!.click());
    expect(names(el)[0]).toBe('Kugou');
    expect(getLyricsPrefs().order[0]).toBe('Kugou');
    const moves = row('Kugou').querySelectorAll<HTMLButtonElement>('.lyrics-source-move');
    expect(moves[0].disabled).toBe(true);
    act(() => moves[1].click());
    expect(names(el)[1]).toBe('Kugou');
    act(() => row('Boidu').querySelector<HTMLElement>('[role="switch"]')!.click());
    expect(getLyricsPrefs().off).toEqual(['Boidu']);
    expect(row('Boidu').className).toContain('off');
  });
});

describe('lyrics source menu', () => {
  it('says which source is in use, why others missed and offers a manual search', () => {
    const onSelect = vi.fn();
    const onSearch = vi.fn();
    const el = mount(
      <LyricsSourceBar
        providers={['Auto', 'Musixmatch', 'LRCLib', 'Boidu']}
        selected="Auto"
        loading={false}
        top="Musixmatch"
        lang="en"
        lyrics={{
          provider: 'Musixmatch',
          text: null,
          synced: [{ time: 1, text: 'a' }],
          upgradedFrom: 'LRCLib',
          failures: [{ provider: 'Boidu', reason: 'No lyrics found for this track' }],
        }}
        onSelect={onSelect}
        onSearch={onSearch}
        onManage={() => {}}
      />
    );
    expect(el.querySelector('.lyrics-provider-caption')?.textContent).toBe('Switched from LRCLib');
    expect(el.querySelector('.lyrics-provider-title .lyrics-provider-star')).not.toBeNull();
    const trigger = el.querySelector<HTMLElement>('.lyrics-provider-trigger')!;
    const item = (label: string) =>
      [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((i) =>
        i.textContent?.startsWith(label)
      )!;
    act(() => trigger.click());
    expect(item('Musixmatch').querySelector('small')?.textContent).toBe('Top source • Showing now');
    expect(item('Boidu').querySelector('small')).not.toBeNull();
    expect(item('LRCLib').querySelector('small')).toBeNull();
    act(() => item('LRCLib').click());
    expect(onSelect).toHaveBeenCalledWith('LRCLib');
    act(() => trigger.click());
    act(() => item('Search manually').click());
    expect(onSearch).toHaveBeenCalledOnce();
  });
});

describe('lyrics controls', () => {
  it('shifts the lines of this song only and keeps the correction for all songs', () => {
    setLyricsSyncOffset(-200);
    const el = mount(
      <LyricsTools
        trackId="one"
        overlay={false}
        secondScreen={false}
        lang="en"
        onToggle={() => {}}
        kanji={false}
      />
    );
    const press = (name: string) =>
      act(() => el.querySelector<HTMLElement>(`[aria-label^="${name}"]`)!.click());
    press('Lyrics 0.5 s earlier');
    press('Lyrics 0.5 s earlier');
    expect(el.querySelector('.lyrics-tool-value')?.textContent).toBe('+1.0 s');
    expect([getLyricsSyncOffset('one'), getLyricsSyncOffset('two')]).toEqual([800, -200]);
    press('Reset the shift');
    expect(getLyricsSyncOffset('one')).toBe(-200);
    expect(localStorage.getItem('zenith_lyrics_fixes')).toBe('[]');
    press('Larger lyrics');
    expect(getLyricsScale()).toBe(110);
  });

  it('searches with the corrected title and starts from it the next time', () => {
    saveLyricsFix('one', { title: 'Better title' });
    const onSearch = vi.fn();
    const el = mount(
      <LyricsSearch
        track={{ id: 'one', title: 'Bad title (Official)', artist: 'Someone' }}
        lyrics={null}
        lang="en"
        onSearch={onSearch}
      />
    );
    const inputs = [...el.querySelectorAll('input')].map((i) => i.value);
    expect(inputs).toEqual(['Better title', 'Someone']);
    act(() => el.querySelector<HTMLElement>('[type="submit"]')!.click());
    expect(onSearch).toHaveBeenCalledWith('Better title', 'Someone');
    for (let i = 0; i < 305; i++) saveLyricsFix(`t${i}`, { offsetMs: 500 });
    expect(lyricsFix('one')).toEqual({});
    expect(lyricsFix('t304').offsetMs).toBe(500);
    localStorage.setItem('zenith_lyrics_fixes', '[null, 3, ["x"]]');
    expect(lyricsFix('x')).toEqual({});
  });
});
