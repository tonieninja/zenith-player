import { useRef, useState, type ReactNode } from 'react';
import {
  Archive,
  Eye,
  Folder,
  FolderOpen,
  ListMusic,
  MoreHorizontal,
  Pin as PinIcon,
  PinOff,
  UserRound,
} from 'lucide-react';
import { collectionOf } from '../api/library';
import { isEditablePlaylist, type Track } from '../api/youtube';
import { useReorder } from '../hooks/useReorder';
import type { translations } from '../i18n';
import { coverAttrs } from '../utils/covers';
import {
  groupPlaylists,
  isHidden,
  isPinned,
  movePin,
  movePlaylist,
  playlistShelf,
  removeFolder,
  setHidden,
  toggleFolder,
  togglePin,
  type Pin,
  type PlaylistFolder,
} from '../utils/playlists';
import { pushToast } from './Toast';
import { clickOnKey } from './ui/keyboard';
import { PopoverMenu, type PopoverItem } from './ui/PopoverMenu';

type T = (typeof translations)['en'];

/** Przypina albo odpina, a przy komplecie mówi, czemu nic się nie stało. */
export function pinAndTell(item: Pin, t: Pick<T, 'pinsFull'>) {
  const next = togglePin(playlistShelf.get(), item);
  if (next) playlistShelf.set(next);
  else pushToast(t.pinsFull, 'info');
}

export function PinButton({
  on,
  onClick,
  className,
  t,
}: {
  on: boolean;
  onClick: () => void;
  className: string;
  t: Record<'pin' | 'unpin', string>;
}) {
  const label = on ? t.unpin : t.pin;
  const Icon = on ? PinOff : PinIcon;
  return (
    <button
      type="button"
      className={className}
      aria-label={label}
      title={label}
      aria-pressed={on}
      onClick={onClick}
    >
      <Icon size={16} />
    </button>
  );
}

function Rows<I extends Pin>({
  items,
  onMove,
  activeId,
  onOpen,
  menu,
  t,
}: {
  items: I[];
  onMove: (from: number, to: number) => void;
  activeId: string | null;
  onOpen: (item: I) => void;
  menu: (item: I, moves: PopoverItem[]) => PopoverItem[];
  t: T;
}) {
  const listRef = useRef<HTMLDivElement | null>(null);
  const { moving, grab, rowClass } = useReorder(
    listRef,
    items.length,
    items.length > 1 ? onMove : undefined
  );
  return (
    <div ref={listRef} className={moving ? 'is-reordering' : undefined}>
      {items.map((item, i) => {
        const move = (key: string, label: string, to: number): PopoverItem => ({
          key,
          label,
          keepOpen: true,
          disabled: to < 0 || to >= items.length,
          onSelect: () => onMove(i, to),
        });
        const moves =
          items.length > 1 ? [move('up', t.moveUp, i - 1), move('down', t.moveDown, i + 1)] : [];
        const own = collectionOf(item.id);
        const Icon = own !== null ? Archive : item.type === 'artist' ? UserRound : ListMusic;
        return (
          <div
            key={item.id}
            data-reorder={i}
            data-drop-list={own === null ? item.id : `collection:${own}`}
            className={`nav-item playlist-link user-playlist-link ${rowClass(i)}${
              item.id === activeId ? ' active' : ''
            }`}
            aria-current={item.id === activeId ? 'page' : undefined}
            role="button"
            tabIndex={0}
            onKeyDown={clickOnKey}
            onClick={() => onOpen(item)}
            title={item.title}
            {...grab(i)}
          >
            {item.cover ? (
              <img
                className={'sidebar-pl-cover' + (item.type === 'artist' ? ' is-round' : '')}
                alt=""
                loading="lazy"
                decoding="async"
                draggable={false}
                {...coverAttrs(item, 'thumb')}
              />
            ) : (
              <Icon size={18} />
            )}
            <span>{item.title}</span>
            <PopoverMenu
              ariaLabel={t.playlistActions}
              trigger={<MoreHorizontal size={16} />}
              items={menu(item, moves)}
            />
          </div>
        );
      })}
    </div>
  );
}

/** Playlisty w pasku bocznym: przypięte, stałe pozycje z `children`, foldery, reszta i ukryte na końcu. */
export function SidebarPlaylists({
  playlists,
  activeId,
  onOpen,
  onEdit,
  onMoveToFolder,
  onRenameFolder,
  children,
  t,
}: {
  playlists: Track[];
  activeId: string | null;
  onOpen: (item: Pin) => void;
  onEdit: (mode: 'rename' | 'delete', pl: Track) => void;
  onMoveToFolder: (id: string) => void;
  onRenameFolder: (folder: PlaylistFolder) => void;
  children: ReactNode;
  t: T;
}) {
  const shelf = playlistShelf.useValue();
  const [showHidden, setShowHidden] = useState(false);
  const { root, byFolder, hidden } = groupPlaylists(shelf, playlists);
  // nazwa i okładka przypiętej listy z konta mogły się zmienić od przypięcia
  const pins = (shelf.pins ?? []).map((p) => playlists.find((x) => x.id === p.id) ?? p);

  const pinItem = (item: Pin): PopoverItem => ({
    key: 'pin',
    label: isPinned(shelf, item.id) ? t.unpin : t.pin,
    onSelect: () => pinAndTell(item, t),
  });
  const menu = (pl: Track, moves: PopoverItem[]): PopoverItem[] => [
    pinItem(pl),
    ...moves,
    { key: 'folder', label: t.moveToFolder, onSelect: () => onMoveToFolder(pl.id) },
    {
      key: 'hide',
      label: isHidden(shelf, pl.id) ? t.plShow : t.plHide,
      onSelect: () => playlistShelf.set(setHidden(shelf, pl.id, !isHidden(shelf, pl.id))),
    },
    ...(isEditablePlaylist(pl.id) || collectionOf(pl.id) !== null
      ? [
          { key: 'rename', label: t.renamePlaylist, onSelect: () => onEdit('rename', pl) },
          {
            key: 'delete',
            label: t.deletePlaylist,
            danger: true,
            onSelect: () => onEdit('delete', pl),
          },
        ]
      : []),
  ];
  const list = (items: Track[]) => (
    <Rows
      items={items}
      onMove={(from, to) => playlistShelf.set(movePlaylist(shelf, playlists, items, from, to))}
      activeId={activeId}
      onOpen={onOpen}
      menu={menu}
      t={t}
    />
  );

  return (
    <>
      {pins.length > 0 && (
        <div className="sidebar-pins" data-testid="sidebar-pins">
          <Rows
            items={pins}
            onMove={(from, to) => playlistShelf.set(movePin(shelf, from, to))}
            activeId={activeId}
            onOpen={onOpen}
            menu={(item, moves) => [pinItem(item), ...moves]}
            t={t}
          />
        </div>
      )}
      {children}
      {shelf.folders.map((f) => (
        <div key={f.id} className="playlist-folder">
          <div
            className="nav-item playlist-link user-playlist-link playlist-folder-head"
            role="button"
            tabIndex={0}
            aria-expanded={!f.collapsed}
            onKeyDown={clickOnKey}
            onClick={() => playlistShelf.set(toggleFolder(shelf, f.id))}
            title={f.name}
          >
            {f.collapsed ? <Folder size={18} /> : <FolderOpen size={18} />}
            <span>{f.name}</span>
            <PopoverMenu
              ariaLabel={t.playlistActions}
              trigger={<MoreHorizontal size={16} />}
              items={[
                { key: 'rename', label: t.renameFolder, onSelect: () => onRenameFolder(f) },
                {
                  key: 'delete',
                  label: t.deleteFolder,
                  danger: true,
                  onSelect: () => playlistShelf.set(removeFolder(shelf, f.id)),
                },
              ]}
            />
          </div>
          {!f.collapsed && (
            <div className="playlist-folder-items">{list(byFolder.get(f.id) ?? [])}</div>
          )}
        </div>
      ))}
      {list(root)}
      {hidden.length > 0 && (
        <>
          <button
            type="button"
            className="nav-item playlist-link sidebar-hidden-toggle"
            aria-expanded={showHidden}
            title={t.plHidden.replace('{n}', String(hidden.length))}
            onClick={() => setShowHidden(!showHidden)}
          >
            <Eye size={18} />
            <span>{t.plHidden.replace('{n}', String(hidden.length))}</span>
          </button>
          {showHidden && <div className="sidebar-hidden">{list(hidden)}</div>}
        </>
      )}
    </>
  );
}
