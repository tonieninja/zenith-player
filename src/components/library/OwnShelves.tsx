import { Archive, Bookmark, FileUp, ListFilter, Plus } from 'lucide-react';
import type { ReactNode } from 'react';
import { type Collection, importM3u, type ShelfView, useOwnShelf } from '../../api/library';
import { errorText, type Strings } from '../../i18n';
import { playlistShelf, tracksLabel } from '../../utils/playlists';
import { pushToast } from '../Toast';

/** Kolekcje w folderach z paska i tagi; jedno i drugie otwiera listę utworów. */
export function OwnShelves({
  onOpen,
  onNew,
  onNewSmart,
  t,
}: {
  onOpen: (view: ShelfView) => void;
  onNew: () => void;
  onNewSmart: () => void;
  t: Strings;
}) {
  const { collections, tags } = useOwnShelf();
  const shelf = playlistShelf.useValue();
  const folderOf = (c: Collection) => shelf.assign[`lib:${c.id}`];
  const groups = [
    { id: '', name: '', list: collections.filter((c) => !folderOf(c)) },
    ...shelf.folders.map((f) => ({
      ...f,
      list: collections.filter((c) => folderOf(c) === f.id),
    })),
  ].filter((g) => !g.id || g.list.length);

  const pickM3u = () =>
    void importM3u().then(
      (r) => {
        if (!r) return;
        if (r.id === null) return pushToast(t.libImportEmpty, 'error');
        pushToast(
          t.libImportDone
            .replace('{n}', String(r.added))
            .replace('{total}', String(r.total))
            .replace('{name}', () => r.name),
          'success'
        );
        onOpen(`lib:${r.id}`);
      },
      (e) => pushToast(errorText(t, e), 'error')
    );
  const tile = (view: ShelfView, icon: ReactNode, name: string, about?: string) => (
    <button key={view} type="button" className="own-shelf" onClick={() => onOpen(view)}>
      <span className="own-shelf-icon">{icon}</span>
      <span className="own-shelf-text">
        <span className="own-shelf-name">{name}</span>
        {about && <span className="own-shelf-about">{about}</span>}
      </span>
    </button>
  );

  return (
    <div data-testid="own-shelves">
      <div className="library-bar">
        <button type="button" className="np-cancel-btn" onClick={onNew}>
          <Plus size={15} /> {t.libNewCollection}
        </button>
        <button type="button" className="np-cancel-btn" onClick={onNewSmart}>
          <ListFilter size={15} /> {t.smartNew}
        </button>
        <button type="button" className="np-cancel-btn" onClick={pickM3u}>
          <FileUp size={15} /> {t.libImportM3u}
        </button>
      </div>
      {!collections.length && !tags.length && (
        <p className="library-empty-list">{t.libLocalEmpty}</p>
      )}
      {groups.map((g) => (
        <section key={g.id} className="library-section">
          {g.name && <h3 className="library-section-title">{g.name}</h3>}
          <div className="own-shelves">
            {!g.id && tile('all', <Bookmark size={20} />, t.libAllSaved)}
            {g.list.map((c) =>
              tile(
                `lib:${c.id}`,
                c.rule ? <ListFilter size={20} /> : <Archive size={20} />,
                c.name,
                c.rule ? t.smartLabel : tracksLabel(c.count, t)
              )
            )}
          </div>
        </section>
      ))}
      {tags.length > 0 && (
        <section className="library-section">
          <h3 className="library-section-title">{t.libTags}</h3>
          <div className="lib-chips">
            {tags.map((g) => (
              <button
                key={g.tag}
                type="button"
                className="lib-chip"
                onClick={() => onOpen(`tag:${g.tag}`)}
              >
                #{g.tag} <span className="lib-chip-count">{g.count}</span>
              </button>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
