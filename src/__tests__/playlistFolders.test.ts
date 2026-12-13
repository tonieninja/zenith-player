import { describe, expect, it } from 'vitest';
import type { Track } from '../api/youtube';
import {
  addFolder,
  arrangeLibrary,
  forgetPlaylist,
  groupPlaylists,
  isPinned,
  MAX_PINS,
  movePin,
  movePlaylist,
  moveToFolder,
  playlistShelf,
  removeFolder,
  renameFolder,
  setHidden,
  syncLibraryPins,
  togglePin,
  type FolderState,
} from '../utils/playlists';

describe('playlist folders', () => {
  it('groups, renames and removes without losing playlists', () => {
    const [s0, id] = addFolder({ folders: [], assign: {} }, '  Chill ');
    let s = s0;
    expect(s.folders[0].name).toBe('Chill');
    s = moveToFolder(s, 'b', id);
    s = moveToFolder(s, 'x', 'nope');
    const items = [{ id: 'a' }, { id: 'b' }, { id: 'c' }];
    let g = groupPlaylists(s, items);
    expect(g.root.map((i) => i.id)).toEqual(['a', 'c']);
    expect(g.byFolder.get(id)!.map((i) => i.id)).toEqual(['b']);
    s = renameFolder(s, id, 'Night');
    expect(s.folders[0].name).toBe('Night');
    s = removeFolder(s, id);
    g = groupPlaylists(s, items);
    expect(g.root).toHaveLength(3);
  });
});

const item = (id: string, type: Track['type'] = 'playlist'): Track => ({
  id,
  type,
  title: id,
  artist: '',
  cover: '',
});
const ids = (list: { id: string }[]) => list.map((x) => x.id).join(' ');
const empty: FolderState = { folders: [], assign: {} };

describe('pinned, hidden and ordered playlists', () => {
  it('pins up to six things and tells when there is no room', () => {
    let s: FolderState = empty;
    for (let i = 0; i < MAX_PINS; i += 1) s = togglePin(s, item(`VLPL${i}`))!;
    expect(togglePin(s, item('VLPLmore'))).toBeNull();
    expect(isPinned(s, 'PL3')).toBe(true);
    s = togglePin(s, item('PL3'))!;
    expect(ids(s.pins!)).toBe('VLPL0 VLPL1 VLPL2 VLPL4 VLPL5');
    expect(ids(movePin(s, 4, 0).pins!)).toBe('VLPL5 VLPL0 VLPL1 VLPL2 VLPL4');
  });

  it('keeps your order, and puts a new playlist on top', () => {
    const all = ['a', 'b', 'c', 'd'].map((x) => item(x));
    let s = movePlaylist(empty, all, all, 3, 0);
    expect(ids(groupPlaylists(s, all).root)).toBe('d a b c');
    s = movePlaylist(s, all, groupPlaylists(s, all).root, 0, 2);
    expect(ids(groupPlaylists(s, all).root)).toBe('a b d c');
    expect(ids(groupPlaylists(s, [...all, item('new')]).root)).toBe('new a b d c');
  });

  it('moves inside a folder without touching the rest', () => {
    const all = ['a', 'b', 'c', 'd', 'e'].map((x) => item(x));
    const [f, id] = addFolder(empty, 'F');
    let s = moveToFolder(moveToFolder(f, 'b', id), 'd', id);
    const inside = groupPlaylists(s, all).byFolder.get(id)!;
    s = movePlaylist(s, all, inside, 0, 1);
    const g = groupPlaylists(s, all);
    expect(ids(g.byFolder.get(id)!)).toBe('d b');
    expect(ids(g.root)).toBe('a c e');
  });

  it('hides playlists in the sidebar and the Library, and lists pinned ones first', () => {
    const all = ['VLa', 'VLb', 'VLc'].map((x) => item(x));
    let s = setHidden(empty, 'a', true);
    s = togglePin(s, item('VLc'))!;
    const g = groupPlaylists(s, all);
    expect([ids(g.root), ids(g.hidden)]).toEqual(['VLb', 'VLa']);
    const sections = [{ title: 'x', items: all }];
    expect(arrangeLibrary(s, sections, 'playlists').map((x) => ids(x.items))).toEqual(['VLc VLb']);
    expect(arrangeLibrary(s, sections, 'landing').map((x) => ids(x.items))).toEqual(['VLb VLc']);
    expect(arrangeLibrary(s, sections, 'history')).toBe(sections);
    expect(ids(groupPlaylists(setHidden(s, 'VLa', false), all).root)).toBe('VLa VLb');
  });

  it('forgets a deleted playlist and follows collections of My library', () => {
    let s = togglePin(empty, item('VLPLx'))!;
    s = togglePin(s, item('lib:1'))!;
    playlistShelf.set(togglePin(s, item('lib:2'))!);
    forgetPlaylist('PLx');
    syncLibraryPins([{ id: 1, name: 'Renamed' }]);
    expect(playlistShelf.get().pins!.map((p) => [p.id, p.title])).toEqual([['lib:1', 'Renamed']]);
  });
});
