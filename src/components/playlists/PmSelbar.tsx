import { Plus, Trash2 } from 'lucide-react';
import type { PlaylistSummary } from '../../api/playlistManager';
import { PopoverMenu } from '../ui/PopoverMenu';
import { fill } from './format';
import type { PlaylistManagerState } from './usePlaylistManager';

export function PmSelbar({ pm, active }: { pm: PlaylistManagerState; active: PlaylistSummary }) {
  const {
    t,
    partial,
    selected,
    setSelected,
    busy,
    editableTargets,
    entries,
    keyOf,
    removeSelected,
    addSelectedTo,
  } = pm;
  return (
    <div className="pm-selbar">
      <label className="pm-check">
        <input
          type="checkbox"
          checked={selected.size > 0 && selected.size === entries.length}
          onChange={(e) => setSelected(e.target.checked ? new Set(entries.map(keyOf)) : new Set())}
        />
        {selected.size ? fill(t.pmSelected, { n: selected.size }) : t.pmSelectAll}
      </label>
      {selected.size > 0 && (
        <>
          <PopoverMenu
            ariaLabel={t.pmAddTo}
            triggerClassName="pm-btn pm-btn-small"
            trigger={
              <>
                <Plus size={14} /> {t.pmAddTo}
              </>
            }
            emptyLabel={t.ctxNoPlaylists}
            items={editableTargets.map((p) => ({
              key: p.id,
              label: p.title,
              onSelect: () => void addSelectedTo(p),
            }))}
          />
          {active.editable && (
            <button
              className="pm-btn pm-btn-small pm-btn-danger"
              disabled={busy || partial}
              onClick={removeSelected}
            >
              <Trash2 size={14} /> {t.pmRemove}
            </button>
          )}
          <button className="pm-btn pm-btn-small" onClick={() => setSelected(new Set())}>
            {t.pmClearSelection}
          </button>
        </>
      )}
      {active.editable && <span className="pm-hint">{t.pmDragHint}</span>}
    </div>
  );
}
