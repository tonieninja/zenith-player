import { Copy, Download, GitMerge, ImagePlus, Play, Trash2, UserPlus } from 'lucide-react';
import type { PlaylistSummary } from '../../api/playlistManager';
import { PopoverMenu } from '../ui/PopoverMenu';
import { asTracks } from './format';
import type { PlaylistManagerState } from './usePlaylistManager';

export function PmActions({ pm, active }: { pm: PlaylistManagerState; active: PlaylistSummary }) {
  const {
    t,
    lists,
    details,
    partial,
    busy,
    setConfirmDelete,
    setSpotifyOpen,
    entries,
    setCover,
    invite,
    stopInvites,
    duplicate,
    mergeWith,
    saveExport,
    onPlay,
  } = pm;
  return (
    <div className="pm-actions">
      <button
        className="pm-btn"
        disabled={!entries.length}
        onClick={() => onPlay(asTracks(entries), 0, active.title)}
      >
        <Play size={15} /> {t.pmPlay}
      </button>
      <button className="pm-btn" disabled={busy || partial || !entries.length} onClick={duplicate}>
        <Copy size={15} /> {t.pmDuplicate}
      </button>
      {active.editable && (
        <PopoverMenu
          ariaLabel={t.pmCover}
          triggerClassName="pm-btn"
          trigger={
            <>
              <ImagePlus size={15} /> {t.pmCover}
            </>
          }
          items={[
            {
              key: 'pick',
              label: t.pmCoverPick,
              disabled: busy,
              onSelect: () => void setCover(false),
            },
            {
              key: 'remove',
              label: t.pmCoverRemove,
              disabled: busy,
              onSelect: () => void setCover(true),
            },
          ]}
        />
      )}
      {active.editable && (
        <PopoverMenu
          ariaLabel={t.pmInvite}
          triggerClassName="pm-btn"
          trigger={
            <>
              <UserPlus size={15} /> {t.pmInvite}
            </>
          }
          items={[
            {
              key: 'link',
              label: t.pmInviteCopy,
              hint: details?.privacy === 'PRIVATE' ? t.pmInviteUnlists : undefined,
              disabled: busy || partial || !details,
              onSelect: () => void invite(),
            },
            {
              key: 'stop',
              label: t.pmInviteStop,
              disabled: busy,
              onSelect: () => void stopInvites(),
            },
          ]}
        />
      )}
      <PopoverMenu
        ariaLabel={t.pmMerge}
        triggerClassName="pm-btn"
        trigger={
          <>
            <GitMerge size={15} /> {t.pmMerge}
          </>
        }
        items={(lists ?? [])
          .filter((p) => p.id !== active.id)
          .map((p) => ({
            key: p.id,
            label: p.title,
            disabled: partial,
            onSelect: () => void mergeWith(p),
          }))}
      />
      <PopoverMenu
        ariaLabel={t.pmExport}
        triggerClassName="pm-btn"
        trigger={
          <>
            <Download size={15} /> {t.pmExport}
          </>
        }
        items={[
          {
            key: 'csv',
            label: t.pmExportCsv,
            disabled: partial || !entries.length,
            onSelect: () => void saveExport('csv'),
          },
          {
            key: 'json',
            label: t.pmExportJson,
            disabled: partial || !entries.length,
            onSelect: () => void saveExport('json'),
          },
          {
            key: 'm3u',
            label: t.pmExportM3u,
            disabled: partial || !entries.length,
            onSelect: () => void saveExport('m3u'),
          },
          {
            key: 'spotify',
            label: t.pmSpotify,
            disabled: partial || !entries.length,
            onSelect: () => setSpotifyOpen(true),
          },
        ]}
      />
      {active.editable && (
        <button
          className="pm-btn pm-btn-danger"
          disabled={busy}
          onClick={() => setConfirmDelete(true)}
        >
          <Trash2 size={15} /> {t.pmDelete}
        </button>
      )}
    </div>
  );
}
