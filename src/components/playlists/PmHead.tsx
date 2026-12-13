import type { PlaylistSummary } from '../../api/playlistManager';
import type { PlaylistPrivacy } from '../../api/youtube';
import { fmtTotal, tracksLabel } from '../../utils/playlists';
import { Select } from '../ui/Select';
import { PmCover } from './PmCover';
import type { PlaylistManagerState } from './usePlaylistManager';

export function PmHead({ pm, active }: { pm: PlaylistManagerState; active: PlaylistSummary }) {
  const {
    t,
    details,
    detailState,
    partial,
    form,
    setForm,
    busy,
    entries,
    mosaic,
    totalSec,
    saveDetails,
    kinds,
  } = pm;
  return (
    <div className="pm-head">
      <PmCover
        className="pm-head-cover"
        src={active.cover}
        seed={active.title}
        kind={active.kind}
        size={40}
        mosaic={mosaic}
      />
      <div className="pm-head-fields">
        <span className="pm-head-stats">
          {kinds.find((k) => k.id === active.kind)?.label}
          {' \u00b7 '}
          {detailState === 'loading' && !entries.length
            ? t.pmLoading
            : tracksLabel(entries.length || active.count || 0, t)}
          {totalSec > 0 && ` \u00b7 ${fmtTotal(totalSec)}`}
        </span>
        {active.editable ? (
          <>
            <label className="pm-field">
              <span>{t.pmName}</span>
              <input
                value={form.title}
                maxLength={150}
                onChange={(e) => setForm({ ...form, title: e.target.value })}
              />
            </label>
            <label className="pm-field">
              <span>{t.pmDescription}</span>
              <textarea
                rows={2}
                maxLength={5000}
                value={form.description}
                onChange={(e) => setForm({ ...form, description: e.target.value })}
              />
            </label>
            <div className="pm-field-row">
              {details?.privacy && (
                <label className="pm-field pm-field-inline">
                  <span>{t.pmPrivacy}</span>
                  <Select<PlaylistPrivacy>
                    value={form.privacy}
                    onChange={(v) => setForm({ ...form, privacy: v })}
                    ariaLabel={t.pmPrivacy}
                    options={[
                      { value: 'PRIVATE', label: t.pmPrivate },
                      { value: 'UNLISTED', label: t.pmUnlisted },
                      { value: 'PUBLIC', label: t.pmPublic },
                    ]}
                  />
                </label>
              )}
              <button
                className="pm-btn pm-btn-accent"
                onClick={saveDetails}
                disabled={busy || partial || !details || !form.title.trim()}
              >
                {t.pmSave}
              </button>
            </div>
          </>
        ) : (
          <>
            <h3 className="pm-head-title">{active.title}</h3>
            {details?.description && <p className="pm-head-desc">{details.description}</p>}
            <p className="pm-readonly">{t.pmReadOnly}</p>
          </>
        )}
      </div>
    </div>
  );
}
