import { Import, Plus, Search } from 'lucide-react';
import type { PlaylistSort } from '../../api/playlistManager';
import { tracksLabel } from '../../utils/playlists';
import { Select } from '../ui/Select';
import { PmCover } from './PmCover';
import type { PlaylistManagerState } from './usePlaylistManager';

export function PmSide({ pm }: { pm: PlaylistManagerState }) {
  const {
    t,
    lists,
    query,
    setQuery,
    sort,
    setSort,
    kind,
    setKind,
    activeId,
    busy,
    setImportOpen,
    shown,
    openPlaylist,
    createNew,
    kinds,
  } = pm;
  return (
    <aside className="pm-side">
      <div className="pm-search">
        <Search size={15} />
        <input
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={t.pmSearch}
          aria-label={t.pmSearch}
        />
      </div>
      <div className="pm-side-tools">
        <Select<PlaylistSort>
          value={sort}
          onChange={setSort}
          ariaLabel={t.pmSortDefault}
          options={[
            { value: 'default', label: t.pmSortDefault },
            { value: 'title', label: t.pmSortTitle },
            { value: 'count', label: t.pmSortCount },
          ]}
        />
        <button className="pm-btn pm-btn-accent" onClick={createNew} disabled={busy}>
          <Plus size={15} /> {t.pmNew}
        </button>
        <button
          className="pm-btn"
          onClick={() => setImportOpen(true)}
          disabled={busy}
          title={t.pmImportTitle}
          aria-label={t.pmImportTitle}
        >
          <Import size={15} />
        </button>
      </div>
      <div className="pm-chips" role="tablist">
        {kinds.map((k) => (
          <button
            key={k.id}
            role="tab"
            aria-selected={kind === k.id}
            className={`pm-chip ${kind === k.id ? 'on' : ''}`}
            onClick={() => setKind(k.id)}
          >
            {k.label}
          </button>
        ))}
      </div>
      <div className="pm-list">
        {lists === null ? (
          <div className="pm-empty">{t.pmLoading}</div>
        ) : shown.length === 0 ? (
          <div className="pm-empty">{lists.length ? t.pmNoMatch : t.pmEmptyList}</div>
        ) : (
          shown.map((p) => (
            <button
              key={p.id}
              className={`pm-list-row ${p.id === activeId ? 'active' : ''}`}
              disabled={busy}
              onClick={() => void openPlaylist(p.id)}
            >
              <PmCover
                className="pm-list-cover"
                src={p.thumb || p.cover}
                seed={p.title}
                kind={p.kind}
              />
              <span className="pm-list-text">
                <span className="pm-list-title">{p.title}</span>
                <span className="pm-list-sub">
                  {p.count !== null ? tracksLabel(p.count, t) : p.subtitle}
                </span>
              </span>
              <span className={`pm-kind pm-kind-${p.kind}`}>
                {kinds.find((k) => k.id === p.kind)?.label}
              </span>
            </button>
          ))
        )}
      </div>
    </aside>
  );
}
