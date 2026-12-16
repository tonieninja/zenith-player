import { describe, expect, it } from 'vitest';
import type { Track } from '../api/youtube';
import {
  addFolder,
  adoptFolders,
  arrangeLibrary,
  collectionLabel,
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
  syncCollections,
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
    s = removeFolder({ ...togglePin(s, item('c'))!, hidden: ['a'], order: ['b'] }, id);
    expect(s).toMatchObject({ folders: [], assign: {}, hidden: ['a'], order: ['b'] });
    g = groupPlaylists(s, items);
    expect([ids(g.root), ids(s.pins!)]).toEqual(['b', 'c']);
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
    const tracks = [{ title: 'x', items: [item('VLa', 'track')] }];
    expect(arrangeLibrary(s, tracks, 'history')).toBe(tracks);
    expect(ids(groupPlaylists(setHidden(s, 'VLa', false), all).root)).toBe('VLa VLb');
  });

  it('forgets a deleted playlist, and all about a collection whose number comes back', () => {
    const [f, id] = addFolder(empty, 'F');
    let s = moveToFolder(moveToFolder(f, 'lib:1', id), 'lib:2', id);
    s = togglePin(s, item('VLPLx'))!;
    s = togglePin(s, item('lib:1'))!;
    s = { ...togglePin(s, item('lib:2'))!, hidden: ['lib:2', 'a'], order: ['lib:2', 'lib:1'] };
    playlistShelf.set(s);
    forgetPlaylist('PLx');
    syncCollections([{ id: 1, name: 'Renamed' }]);
    const now = playlistShelf.get();
    expect(now.pins!.map((p) => [p.id, p.title])).toEqual([['lib:1', 'Renamed']]);
    expect(now).toMatchObject({ assign: { 'lib:1': id }, hidden: ['a'], order: ['lib:1'] });
    syncCollections([{ id: 1, name: 'Renamed' }]);
    expect(playlistShelf.get()).toBe(now);
  });

  it('moves old collection folders next to the playlist ones', () => {
    const [f, id] = addFolder(empty, 'Work');
    const s = adoptFolders(f, [
      { id: 1, folder: 'Work' },
      { id: 2, folder: ' Night ' },
      { id: 3, folder: 'Night' },
    ]);
    expect(s.folders.map((x) => x.name)).toEqual(['Work', 'Night']);
    expect(s.assign).toEqual({ 'lib:1': id, 'lib:2': s.folders[1].id, 'lib:3': s.folders[1].id });
    expect(collectionLabel(s, { id: 2, name: 'Rain' })).toBe('Night / Rain');
    expect(collectionLabel(s, { id: 9, name: 'Rain' })).toBe('Rain');
  });
});
