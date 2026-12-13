import type { ReactNode } from 'react';
import { ArrowDownWideNarrow, ArrowUpNarrowWide } from 'lucide-react';
import type { Strings } from '../../i18n';
import type { ListSort, ListView } from '../../utils/listView';
import { Select } from './Select';

const LABELS = {
  order: 'libSortOrder',
  title: 'libSortTitle',
  artist: 'libSortArtist',
  album: 'typeAlbum',
  time: 'sortTime',
  plays: 'libSortPlays',
  recent: 'libSortRecent',
} as const satisfies Record<ListSort, keyof Strings>;

/** Przyklejony pasek nad listą: szukanie, kolejność i jej odwrócenie. */
export function ListTools({
  view,
  onChange,
  sorts,
  order,
  children,
  t,
}: {
  view: ListView;
  onChange: (patch: Partial<ListView>) => void;
  sorts: ListSort[];
  /** Nazwa kolejności, w jakiej lista przyszła. */
  order?: string;
  children?: ReactNode;
  t: Strings;
}) {
  return (
    <div className="collection-tools">
      <input
        type="search"
        data-find=""
        className="lib-input"
        aria-label={t.libSearch}
        placeholder={t.libSearch}
        value={view.query}
        onChange={(e) => onChange({ query: e.target.value })}
      />
      {children}
      <Select<ListSort>
        value={view.by}
        ariaLabel={t.libSort}
        onChange={(by) => onChange({ by, desc: false })}
        options={sorts.map((by) => ({
          value: by,
          label: (by === 'order' && order) || t[LABELS[by]],
        }))}
      />
      <button
        type="button"
        className="np-cancel-btn"
        aria-label={t.sortReverse}
        title={t.sortReverse}
        aria-pressed={view.desc}
        onClick={() => onChange({ desc: !view.desc })}
      >
        {view.desc ? <ArrowDownWideNarrow size={16} /> : <ArrowUpNarrowWide size={16} />}
      </button>
    </div>
  );
}
