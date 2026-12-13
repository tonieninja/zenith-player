import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useLatest } from '../hooks/useLatest';
import { fmtTotal, tracksLabel } from '../utils/playlists';
import { openUrl } from '@tauri-apps/plugin-opener';
import {
  ChevronLeft,
  Copy,
  Download,
  GitMerge,
  GripVertical,
  ImagePlus,
  Import,
  Heart,
  ListMusic,
  Music2,
  Play,
  Plus,
  Search,
  Trash2,
  UserPlus,
  X,
} from 'lucide-react';
import { errorText, type Language, translations } from '../i18n';
import { isTypingEvent } from '../utils/dom';
import { ModalOverlay } from './ui/ModalOverlay';
import {
  createPlaylist,
  deletePlaylist,
  invalidateLibraryCache,
  searchSongsStrict,
  SessionExpiredError,
  type PlaylistPrivacy,
  type Track,
} from '../api/youtube';
import {
  addMissingTracks,
  changeCover,
  closeInvites,
  createWithTracks,
  inviteLink,
  samePlaylist,
  markOwned,
  preserveOwned,
  exportPlaylist,
  filterAndSort,
  listAllPlaylists,
  loadPlaylistDetails,
  moveEntry,
  removeEntries,
  reorder,
  updatePlaylistDetails,
  type PlaylistDetails,
  type PlaylistEntry,
  type PlaylistFile,
  type PlaylistKind,
  type PlaylistSort,
  type PlaylistSummary,
} from '../api/playlistManager';
import {
  connectSpotify,
  disconnectSpotify,
  exportToSpotify,
  getSpotifyClientId,
  canReadSpotifyPlaylists,
  isSpotifyConnected,
  listSpotifyPlaylists,
  matchOnYoutube,
  setSpotifyClientId,
  spotifyPlaylistTracks,
  spotifyTokenUnreadable,
  SPOTIFY_REDIRECT_URI,
  type ExportResult,
  type ImportResult,
  type SpotifyPlaylist,
  type SpotifyTrack,
} from '../api/spotify';
import {
  isTrackListText,
  parseTrackList,
  readPlaylistLink,
  SERVICE_NAMES,
} from '../api/linkImport';
import { Select } from './ui/Select';
import { PopoverMenu } from './ui/PopoverMenu';
import { copyLink } from '../plugins/copyTrackLink';
import { pushToast } from './Toast';
import './PlaylistManager.css';

const fill = (s: string, vars: Record<string, string | number>) =>
  s.replace(/\{(\w+)\}/g, (_, k) => String(vars[k] ?? ''));

const fmtDur = (s: number | null) =>
  s === null ? '' : `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;

const COVER_HUES = [262, 218, 330, 188, 24, 145, 290, 205];

const asTracks = (list: PlaylistEntry[]): Track[] =>
  list.map((e) => ({
    id: e.videoId,
    type: 'track',
    title: e.title,
    artist: e.artist,
    cover: e.cover,
  }));

type PmRowActions = {
  dragStart: (i: number) => void;
  dragOver: (i: number) => boolean;
  dragEnd: () => void;
  drop: (i: number) => void;
  play: (i: number) => void;
  toggle: (key: string) => void;
};

const PmTrackRow = memo(function PmTrackRow({
  entry: e,
  index: i,
  rowKey,
  selected,
  dropTarget,
  dragging,
  canDrag,
  actions,
}: {
  entry: PlaylistEntry;
  index: number;
  rowKey: string;
  selected: boolean;
  dropTarget: boolean;
  dragging: boolean;
  canDrag: boolean;
  actions: PmRowActions;
}) {
  return (
    <div
      className={`pm-track ${selected ? 'sel' : ''} ${dropTarget ? 'drop' : ''} ${dragging ? 'dragging' : ''}`}
      draggable={canDrag}
      onDragStart={(ev) => {
        actions.dragStart(i);
        ev.dataTransfer.effectAllowed = 'move';
        ev.dataTransfer.setData('text/plain', String(i));
      }}
      onDragOver={(ev) => {
        if (actions.dragOver(i)) ev.preventDefault();
      }}
      onDragEnd={actions.dragEnd}
      onDrop={(ev) => {
        ev.preventDefault();
        actions.drop(i);
      }}
      onDoubleClick={() => actions.play(i)}
    >
      {canDrag && <GripVertical size={15} className="pm-grip" />}
      <input
        type="checkbox"
        aria-label={e.title}
        checked={selected}
        onChange={() => actions.toggle(rowKey)}
      />
      <span className="pm-track-n">{i + 1}</span>
      <PmCover className="pm-track-cover" src={e.cover} seed={e.title} size={14} />
      <span className="pm-track-text">
        <span className="pm-track-title">{e.title}</span>
        <span className="pm-track-artist">{e.artist}</span>
      </span>
      <span className="pm-track-album">{e.album}</span>
      <span className="pm-track-dur">{fmtDur(e.durationSec)}</span>
    </div>
  );
});

function hueFor(seed: string): number {
  let h = 0;
  for (let i = 0; i < seed.length; i += 1) h = (h * 31 + seed.charCodeAt(i)) >>> 0;
  return COVER_HUES[h % COVER_HUES.length];
}

function PmCover({
  src,
  seed,
  kind,
  mosaic,
  className,
  size = 18,
}: {
  src?: string;
  seed: string;
  kind?: PlaylistKind;
  mosaic?: string[];
  className: string;
  size?: number;
}) {
  const [broken, setBroken] = useState(false);
  useEffect(() => setBroken(false), [src]);
  if (src && !broken) {
    return (
      <img className={className} src={src} alt="" loading="lazy" onError={() => setBroken(true)} />
    );
  }
  const tiles = (mosaic ?? []).filter(Boolean).slice(0, 4);
  if (tiles.length === 4) {
    return (
      <span className={`${className} pm-mosaic`}>
        {tiles.map((t, i) => (
          <img key={i} src={t} alt="" loading="lazy" />
        ))}
      </span>
    );
  }
  const hue = kind === 'liked' ? 340 : hueFor(seed);
  return (
    <span
      className={`${className} pm-cover-ph`}
      style={{
        background: `linear-gradient(135deg, hsl(${hue} 70% 58%), hsl(${(hue + 48) % 360} 65% 34%))`,
      }}
    >
      {kind === 'liked' ? <Heart size={size} fill="currentColor" /> : <ListMusic size={size} />}
    </span>
  );
}

export function PlaylistManager({
  lang,
  ownerName,
  onClose,
  onPlay,
  onChanged,
  onSessionExpired,
  importLink,
}: {
  lang: Language;
  ownerName: string | null;
  importLink?: string;
  onClose: () => void;
  onPlay: (tracks: Track[], index: number, title: string) => void;
  onChanged?: (change?: { deletedId?: string }) => void;
  onSessionExpired?: () => void;
}) {
  const t = translations[lang];
  const [lists, setLists] = useState<PlaylistSummary[] | null>(null);
  const [query, setQuery] = useState('');
  const [sort, setSort] = useState<PlaylistSort>('default');
  const [kind, setKind] = useState<PlaylistKind | 'all'>('all');
  const [activeId, setActiveId] = useState<string | null>(null);
  const [details, setDetails] = useState<PlaylistDetails | null>(null);
  const [detailState, setDetailState] = useState<'idle' | 'loading' | 'failed'>('idle');
  // pierwsze strony są już widoczne, reszta się dociąga; kopia czy eksport wzięłyby tylko ten kawałek
  const [partial, setPartial] = useState(false);
  const moveChain = useRef<Promise<unknown>>(Promise.resolve());
  const [form, setForm] = useState({
    title: '',
    description: '',
    privacy: 'PRIVATE' as PlaylistPrivacy,
  });
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [dragFrom, setDragFrom] = useState<number | null>(null);
  const [dragOver, setDragOver] = useState<number | null>(null);
  const [spotifyOpen, setSpotifyOpen] = useState(false);
  const [importOpen, setImportOpen] = useState(!!importLink);
  const reqRef = useRef(0);
  const aliveRef = useRef(true);
  // po zamknięciu menedżera doczytywanie stron i sprawdzanie właściciela zabierały limit zapytań odtwarzaczowi
  useEffect(() => {
    aliveRef.current = true;
    return () => {
      aliveRef.current = false;
      reqRef.current += 1;
    };
  }, []);

  // właściciel listy się nie zmienia, więc każdą zapisaną sprawdzamy raz, a nie po każdej edycji od nowa
  const ownerChecked = useRef(new Set<string>());
  const refreshLists = useCallback(async () => {
    try {
      const fresh = await listAllPlaylists(lang, ownerName);
      setLists((prev) => preserveOwned(fresh, prev));
      // trzy naraz: setka zapisanych list wysłana jednocześnie to proszenie się o limit zapytań
      const checked = ownerChecked.current;
      const todo = fresh.filter(
        (p) => p.kind === 'saved' && /^(VL)?PL/.test(p.id) && !checked.has(p.id)
      );
      todo.forEach((p) => checked.add(p.id));
      const mine: string[] = [];
      void Promise.all(
        Array.from({ length: 3 }, async () => {
          for (let p = todo.shift(); p && aliveRef.current; p = todo.shift()) {
            const d = await loadPlaylistDetails(p.id, lang, 0).catch(() => null);
            if (!d) checked.delete(p.id);
            else if (d.owned) mine.push(p.id);
          }
        })
      ).then(() => {
        if (mine.length)
          setLists((prev) => (prev ? mine.reduce((acc, id) => markOwned(acc, id), prev) : prev));
      });
    } catch {
      setLists([]);
    }
  }, [lang, ownerName]);

  useEffect(() => {
    void refreshLists();
  }, [refreshLists]);

  const active = useMemo(
    () => (activeId && lists?.find((p) => samePlaylist(p.id, activeId))) || null,
    [lists, activeId]
  );
  // te same warunki co w saveDetails; przy niezapisanych zmianach klik obok okna go nie zamyka
  const dirty =
    !!active &&
    !!details &&
    !partial &&
    (form.title.trim() !== (details.title || active.title) ||
      form.description !== details.description ||
      (!!details.privacy && form.privacy !== details.privacy));

  // okienka Spotify obsługują Escape same; przy niezapisanych zmianach Escape nie zamyka, tak jak klik obok
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented || isTypingEvent(e)) return;
      if (spotifyOpen || importOpen) return;
      if (confirmDelete) setConfirmDelete(false);
      else if (!dirty) onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose, confirmDelete, spotifyOpen, importOpen, dirty]);
  const shown = useMemo(
    () => filterAndSort(lists ?? [], query, sort, kind === 'all' ? undefined : [kind]),
    [lists, query, sort, kind]
  );
  const editableTargets = useMemo(
    () => (lists ?? []).filter((p) => p.editable && p.id !== activeId),
    [lists, activeId]
  );

  const openPlaylist = useCallback(
    async (id: string) => {
      const req = ++reqRef.current;
      setActiveId(id);
      setSelected(new Set());
      setConfirmDelete(false);
      setDetails(null);
      // formularz poprzedniej playlisty zapisałby jej nazwę i prywatność tej nowej
      setForm({ title: '', description: '', privacy: 'PRIVATE' });
      setDetailState('loading');
      setPartial(true);
      try {
        const d = await loadPlaylistDetails(
          id,
          lang,
          60,
          (part) => {
            if (req !== reqRef.current) return;
            setDetails(part);
            setDetailState('idle');
          },
          () => req !== reqRef.current
        );
        if (req !== reqRef.current) return;
        setPartial(false);
        setDetails(d);
        if (d.owned) setLists((prev) => (prev ? markOwned(prev, id) : prev));
        const summary = lists?.find((p) => samePlaylist(p.id, id));
        setForm({
          title: d.title || summary?.title || '',
          description: d.description,
          privacy: d.privacy ?? 'PRIVATE',
        });
        setDetailState('idle');
      } catch {
        // lista zostaje oznaczona jako niepełna, żeby eksport, duplikat ani scalanie nie zapisały jej ucięcia
        if (req === reqRef.current) setDetailState('failed');
      }
    },
    [lang, lists]
  );

  const run = async (fn: () => Promise<void>, failMsg = t.pmActionFailed) => {
    if (busy) return;
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      if (e instanceof SessionExpiredError) {
        pushToast(t.sessionExpired, 'error');
        onSessionExpired?.();
      } else {
        pushToast(failMsg, 'error');
      }
    } finally {
      setBusy(false);
    }
  };

  const entries = details?.entries ?? [];
  // mozaika bierze 4 okładki, a przeliczanie całej listy szło przy każdym kliknięciu w edytorze
  const mosaic = useMemo(() => {
    const seen = new Set<string>();
    for (const e of details?.entries ?? []) {
      if (e.cover) seen.add(e.cover);
      if (seen.size === 4) break;
    }
    return [...seen];
  }, [details?.entries]);
  const totalSec = entries.reduce((sum, e) => sum + (e.durationSec ?? 0), 0);
  const selectedEntries = entries.filter((e) => selected.has(e.setVideoId || e.videoId));
  const keyOf = (e: PlaylistEntry) => e.setVideoId || e.videoId;

  const saveDetails = () =>
    run(async () => {
      if (!active || !details || partial) return;
      const req = reqRef.current;
      const change: { title?: string; description?: string; privacy?: PlaylistPrivacy } = {};
      if (form.title.trim() !== (details.title || active.title)) change.title = form.title;
      if (form.description !== details.description) change.description = form.description;
      if (details.privacy && form.privacy !== details.privacy) change.privacy = form.privacy;
      if (!Object.keys(change).length) return;
      await updatePlaylistDetails(active.id, change, lang);
      if (req === reqRef.current)
        setDetails({
          ...details,
          title: form.title.trim(),
          description: form.description,
          privacy: details.privacy ? form.privacy : null,
        });
      setLists(
        (prev) =>
          prev?.map((p) => (p.id === active.id ? { ...p, title: form.title.trim() } : p)) ?? prev
      );
      pushToast(t.pmSaved, 'success', 1800);
      onChanged?.();
    }, t.pmSaveFailed);

  const setCover = (remove: boolean) =>
    run(async () => {
      if (!active) return;
      const cover = await changeCover(active.id, remove, lang);
      if (cover === null) return;
      setLists(
        (prev) =>
          prev?.map((p) => (p.id === active.id ? { ...p, cover, thumb: undefined } : p)) ?? prev
      );
      pushToast(t.pmSaved, 'success', 1800);
      onChanged?.();
    }, t.pmCoverFailed);

  const invite = () =>
    run(async () => {
      if (!active || !details) return;
      const req = reqRef.current;
      const url = await inviteLink(active.id, details.privacy === 'PRIVATE', lang);
      if (details.privacy === 'PRIVATE' && req === reqRef.current) {
        setDetails({ ...details, privacy: 'UNLISTED' });
        setForm((f) => ({ ...f, privacy: 'UNLISTED' }));
      }
      const ok = await copyLink(url);
      pushToast(ok ? t.pmInviteCopied : t.linkCopyFailed, ok ? 'success' : 'error', 5000);
    }, t.pmInviteFailed);

  const stopInvites = () =>
    run(async () => {
      if (!active) return;
      await closeInvites(active.id, lang);
      pushToast(t.pmInviteStopped, 'success');
    }, t.pmInviteStopFailed);

  const createNew = () =>
    run(async () => {
      const raw = await createPlaylist(t.pmNewDefaultName, '', 'PRIVATE', lang);
      if (!raw) throw new Error('no playlist id');
      const id = raw.startsWith('VL') ? raw : `VL${raw}`;
      pushToast(fill(t.pmCreated, { name: t.pmNewDefaultName }), 'success', 1800);
      onChanged?.();
      for (let i = 0; i < 4; i += 1) {
        // YouTube pokazuje nową listę z opóźnieniem; ponowienie z pamięci podręcznej nigdy by jej nie zobaczyło
        invalidateLibraryCache();
        const fresh = await listAllPlaylists(lang, ownerName).catch(() => null);
        if (fresh?.some((p) => samePlaylist(p.id, id))) {
          setLists((prev) => preserveOwned(fresh, prev, [id]));
          break;
        }
        if (i === 3) {
          const stub: PlaylistSummary = {
            id,
            title: t.pmNewDefaultName,
            subtitle: '',
            cover: '',
            count: 0,
            kind: 'own',
            editable: true,
          };
          setLists((prev) => [stub, ...preserveOwned(fresh ?? prev ?? [], prev)]);
        }
        await new Promise((r) => setTimeout(r, 800));
      }
      void openPlaylist(id);
    });

  const duplicate = () =>
    run(async () => {
      if (!active || partial) return;
      const name = fill(t.pmCopyOf, { name: active.title });
      await createWithTracks(
        name,
        details?.description ?? '',
        'PRIVATE',
        entries.map((e) => e.videoId),
        lang
      );
      pushToast(fill(t.pmDuplicated, { name }), 'success');
      await refreshLists();
      onChanged?.();
    });

  const mergeWith = (other: PlaylistSummary) =>
    run(async () => {
      if (!active || partial) return;
      const theirs = await loadPlaylistDetails(other.id, lang);
      const name = fill(t.pmMergedName, { a: active.title, b: other.title }).slice(0, 150);
      await createWithTracks(
        name,
        '',
        'PRIVATE',
        [...entries, ...theirs.entries].map((e) => e.videoId),
        lang
      );
      pushToast(fill(t.pmMerged, { name }), 'success');
      await refreshLists();
      onChanged?.();
    });

  const doDelete = () =>
    run(async () => {
      if (!active) return;
      await deletePlaylist(active.id, lang);
      setConfirmDelete(false);
      setActiveId(null);
      setDetails(null);
      setLists((prev) => prev?.filter((p) => p.id !== active.id) ?? prev);
      pushToast(t.pmDeleted, 'success');
      onChanged?.({ deletedId: active.id });
    });

  const removeSelected = () =>
    run(async () => {
      if (!active || !details || partial || !selectedEntries.length) return;
      const req = reqRef.current;
      const removed = await removeEntries(active.id, selectedEntries, lang);
      if (!removed.length) throw new Error('nothing removable');
      const gone = new Set(removed.map(keyOf));
      // po przełączeniu playlisty w trakcie stara lista nadpisałaby widok nowej
      if (req === reqRef.current) {
        setDetails({ ...details, entries: entries.filter((e) => !gone.has(keyOf(e))) });
        setSelected(new Set());
      }
      pushToast(fill(t.pmRemoved, { count: tracksLabel(gone.size, t) }), 'success');
      onChanged?.();
    });

  const addSelectedTo = (target: PlaylistSummary) =>
    run(async () => {
      if (partial && !selectedEntries.length) return;
      const ids = (selectedEntries.length ? selectedEntries : entries).map((e) => e.videoId);
      if (!ids.length) return;
      const added = await addMissingTracks(target.id, ids, lang);
      if (!added) {
        pushToast(fill(t.alreadyInPlaylist, { name: target.title }), 'info');
        return;
      }
      pushToast(fill(t.pmAdded, { count: tracksLabel(added, t), name: target.title }), 'success');
      onChanged?.();
    });

  const rowStateRef = useLatest({
    dragFrom,
    entries,
    active,
    onPlay,
    onDrop: (to: number) => onDrop(to),
  });
  // stałe akcje: wiersze w memo renderują się tylko, gdy zmienia się ich własny stan, a nie cała lista
  const rowActions = useMemo<PmRowActions>(
    () => ({
      dragStart: (i) => setDragFrom(i),
      dragOver: (i) => {
        if (rowStateRef.current.dragFrom === null) return false;
        setDragOver(i);
        return true;
      },
      dragEnd: () => {
        setDragFrom(null);
        setDragOver(null);
      },
      drop: (i) => rowStateRef.current.onDrop(i),
      play: (i) => {
        const r = rowStateRef.current;
        if (r.active) r.onPlay(asTracks(r.entries), i, r.active.title);
      },
      toggle: (k) =>
        setSelected((prev) => {
          const next = new Set(prev);
          if (next.has(k)) next.delete(k);
          else next.add(k);
          return next;
        }),
    }),
    [rowStateRef]
  );

  const onDrop = (to: number) => {
    const from = dragFrom;
    setDragFrom(null);
    setDragOver(null);
    // kolejna doczytana strona nadpisałaby zmianę zrobioną w trakcie ładowania
    if (from === null || from === to || !active?.editable || !details || partial) return;
    const before = entries;
    const id = active.id;
    const req = reqRef.current;
    setDetails({ ...details, entries: reorder(entries, from, to) });
    // przesunięcia po kolei: równoległe liczyły pozycje z różnych wersji listy
    moveChain.current = moveChain.current
      .then(() => moveEntry(id, before, from, to, lang))
      .catch(() => {
        pushToast(t.pmMoveFailed, 'error');
        if (req === reqRef.current) void openPlaylist(id);
      });
  };

  const saveExport = (ext: PlaylistFile) =>
    run(async () => {
      if (!active || partial) return;
      const path = await exportPlaylist(ext, active.title, entries);
      pushToast(fill(t.pmExportSaved, { path }), 'success', 6000);
    });

  const kinds: { id: PlaylistKind | 'all'; label: string }[] = [
    { id: 'all', label: t.pmKindAll },
    { id: 'own', label: t.pmKindOwn },
    { id: 'saved', label: t.pmKindSaved },
    { id: 'liked', label: t.pmKindLiked },
    { id: 'generated', label: t.pmKindGenerated },
  ];

  return (
    <ModalOverlay onClick={() => !dirty && onClose()} testId="playlist-manager-overlay">
      <div className="glass-modal-container pm-modal" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>{t.pmTitle}</h2>
          <button
            type="button"
            className="modal-close-icon"
            aria-label={t.winClose}
            title={t.winClose}
            onClick={onClose}
          >
            <X size={26} />
          </button>
        </div>
        <div className={`pm-body ${active ? 'has-active' : ''}`}>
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

          <section className="pm-main">
            {!active ? (
              <div className="pm-empty pm-empty-big">
                <Music2 size={34} />
                <span>{t.pmPick}</span>
              </div>
            ) : (
              <>
                <button className="pm-back" onClick={() => setActiveId(null)}>
                  <ChevronLeft size={16} /> {t.pmBack}
                </button>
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
                        {details?.description && (
                          <p className="pm-head-desc">{details.description}</p>
                        )}
                        <p className="pm-readonly">{t.pmReadOnly}</p>
                      </>
                    )}
                  </div>
                </div>

                <div className="pm-actions">
                  <button
                    className="pm-btn"
                    disabled={!entries.length}
                    onClick={() => onPlay(asTracks(entries), 0, active.title)}
                  >
                    <Play size={15} /> {t.pmPlay}
                  </button>
                  <button
                    className="pm-btn"
                    disabled={busy || partial || !entries.length}
                    onClick={duplicate}
                  >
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

                {entries.length > 0 && (
                  <div className="pm-selbar">
                    <label className="pm-check">
                      <input
                        type="checkbox"
                        checked={selected.size > 0 && selected.size === entries.length}
                        onChange={(e) =>
                          setSelected(e.target.checked ? new Set(entries.map(keyOf)) : new Set())
                        }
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
                        <button
                          className="pm-btn pm-btn-small"
                          onClick={() => setSelected(new Set())}
                        >
                          {t.pmClearSelection}
                        </button>
                      </>
                    )}
                    {active.editable && <span className="pm-hint">{t.pmDragHint}</span>}
                  </div>
                )}

                <div className="pm-tracks">
                  {detailState === 'loading' && (
                    <div className="pm-skeleton" aria-label={t.pmLoading}>
                      {Array.from({ length: 8 }, (_, i) => (
                        <span key={i} />
                      ))}
                    </div>
                  )}
                  {detailState === 'failed' && <div className="pm-empty">{t.pmLoadFailed}</div>}
                  {detailState === 'idle' && details && entries.length === 0 && (
                    <div className="pm-empty pm-empty-big">
                      <ListMusic size={34} />
                      <span>{t.pmEmptyTracks}</span>
                    </div>
                  )}
                  {entries.map((e, i) => {
                    const k = keyOf(e);
                    return (
                      <PmTrackRow
                        key={`${k}-${i}`}
                        entry={e}
                        index={i}
                        rowKey={k}
                        selected={selected.has(k)}
                        dropTarget={dragOver === i}
                        dragging={dragFrom === i}
                        canDrag={active.editable && !partial && Boolean(e.setVideoId)}
                        actions={rowActions}
                      />
                    );
                  })}
                </div>
              </>
            )}
          </section>
        </div>

        {confirmDelete && active && (
          <div className="pm-dialog-backdrop" onClick={() => setConfirmDelete(false)}>
            <div className="pm-dialog" role="alertdialog" onClick={(e) => e.stopPropagation()}>
              <p>{fill(t.pmDeleteConfirm, { name: active.title })}</p>
              <div className="pm-dialog-actions">
                <button className="pm-btn" autoFocus onClick={() => setConfirmDelete(false)}>
                  {t.pmCancel}
                </button>
                <button className="pm-btn pm-btn-danger" disabled={busy} onClick={doDelete}>
                  {t.pmDeleteYes}
                </button>
              </div>
            </div>
          </div>
        )}

        {spotifyOpen && active && (
          <SpotifyExport
            lang={lang}
            name={active.title}
            description={details?.description ?? ''}
            entries={entries}
            onClose={() => setSpotifyOpen(false)}
          />
        )}
        {importOpen && (
          <PlaylistImport
            lang={lang}
            initialLink={importLink}
            onClose={() => setImportOpen(false)}
            onImported={(name) => {
              pushToast(fill(t.pmSpotifyImported, { name }), 'success');
              void refreshLists();
              onChanged?.();
            }}
          />
        )}
      </div>
    </ModalOverlay>
  );
}

// fokus na okienko i Escape jak klik w tło; w trakcie dopasowywania close jest puste, więc nic się nie dzieje
function useSpotifyDialog(close: (() => void) | undefined) {
  const ref = useRef<HTMLDivElement | null>(null);
  const closeRef = useLatest(close);
  useEffect(() => ref.current?.focus(), []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented || !closeRef.current) return;
      e.preventDefault();
      closeRef.current();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [closeRef]);
  return ref;
}

function SpotifyExport({
  lang,
  name,
  description,
  entries,
  onClose,
}: {
  lang: Language;
  name: string;
  description: string;
  entries: PlaylistEntry[];
  onClose: () => void;
}) {
  const t = translations[lang];
  const [connected, setConnected] = useState(isSpotifyConnected());
  const [phase, setPhase] = useState<'idle' | 'matching' | 'done'>('idle');
  const dialogRef = useSpotifyDialog(phase === 'matching' ? undefined : onClose);
  const [progress, setProgress] = useState({ done: 0, total: entries.length });
  const [result, setResult] = useState<ExportResult | null>(null);
  const [error, setError] = useState<string | null>(null);

  const start = async () => {
    setError(null);
    setPhase('matching');
    try {
      const r = await exportToSpotify(name, description, entries, (done, total) =>
        setProgress({ done, total })
      );
      setResult(r);
      setPhase('done');
    } catch (e) {
      setError(fill(t.pmSpotifyFailed, { err: errorText(t, e) }));
      setPhase('idle');
      if (String((e as Error).message).includes('not connected')) setConnected(false);
    }
  };

  return (
    <div className="pm-dialog-backdrop" onClick={phase === 'matching' ? undefined : onClose}>
      <div
        ref={dialogRef}
        tabIndex={-1}
        className="pm-dialog pm-spotify"
        role="dialog"
        aria-label={t.pmSpotify}
        onClick={(e) => e.stopPropagation()}
      >
        <h3>{t.pmSpotify}</h3>
        {!connected ? (
          <SpotifyConnect
            lang={lang}
            failText={t.pmSpotifyFailed}
            onClose={onClose}
            onConnected={() => setConnected(true)}
          />
        ) : phase === 'done' && result ? (
          <>
            <p>{fill(t.pmSpotifyDone, { matched: result.matched, total: entries.length })}</p>
            {result.unmatched.length > 0 && (
              <div className="pm-unmatched">
                <span>{t.pmSpotifyUnmatched}</span>
                <ul>
                  {result.unmatched.map((e, i) => (
                    <li key={`${e.videoId}-${i}`}>
                      {e.title} <em>{e.artist}</em>
                    </li>
                  ))}
                </ul>
              </div>
            )}
            <div className="pm-dialog-actions">
              <button className="pm-btn" onClick={onClose}>
                {t.pmCancel}
              </button>
              <button
                className="pm-btn pm-btn-accent"
                onClick={() => void openUrl(result.playlistUrl)}
              >
                {t.pmSpotifyOpen}
              </button>
            </div>
          </>
        ) : (
          <>
            <p className="pm-hint">{t.pmSpotifyConnected}</p>
            {phase === 'matching' && (
              <div className="pm-progress">
                <div style={{ width: `${(progress.done / Math.max(1, progress.total)) * 100}%` }} />
                <span>{fill(t.pmSpotifyMatching, progress)}</span>
              </div>
            )}
            <div className="pm-dialog-actions">
              <button
                className="pm-btn"
                disabled={phase === 'matching'}
                onClick={() => {
                  disconnectSpotify();
                  setConnected(false);
                }}
              >
                {t.pmSpotifyDisconnect}
              </button>
              <button
                className="pm-btn pm-btn-accent"
                disabled={phase === 'matching'}
                onClick={() => void start()}
              >
                {t.pmSpotify}
              </button>
            </div>
          </>
        )}
        {error && <p className="pm-error">{error}</p>}
      </div>
    </div>
  );
}

function SpotifyConnect({
  lang,
  failText,
  onClose,
  onConnected,
}: {
  lang: Language;
  failText: string;
  onClose: () => void;
  onConnected: () => void;
}) {
  const t = translations[lang];
  const [clientId, setClientId] = useState(getSpotifyClientId());
  const [waiting, setWaiting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [unreadable] = useState(spotifyTokenUnreadable);

  const connect = async () => {
    setError(null);
    setSpotifyClientId(clientId);
    setWaiting(true);
    try {
      await connectSpotify();
      onConnected();
    } catch (e) {
      setError(fill(failText, { err: errorText(t, e) }));
    } finally {
      setWaiting(false);
    }
  };

  return (
    <>
      <label className="pm-field">
        <span>{t.pmSpotifyClientId}</span>
        <input value={clientId} onChange={(e) => setClientId(e.target.value)} spellCheck={false} />
      </label>
      <p className="pm-hint">{fill(t.pmSpotifyClientHelp, { uri: SPOTIFY_REDIRECT_URI })}</p>
      {unreadable && !error && (
        <p className="pm-error">{fill(t.pmSpotifyUnreadable, { err: unreadable })}</p>
      )}
      <div className="pm-dialog-actions">
        <button className="pm-btn" onClick={onClose}>
          {t.pmCancel}
        </button>
        <button
          className="pm-btn pm-btn-accent"
          disabled={!clientId.trim() || waiting}
          onClick={() => void connect()}
        >
          {waiting ? t.pmSpotifyWaiting : t.pmSpotifyConnect}
        </button>
      </div>
      {error && <p className="pm-error">{error}</p>}
    </>
  );
}

export function PlaylistImport({
  lang,
  initialLink,
  onClose,
  onImported,
}: {
  lang: Language;
  initialLink?: string;
  onClose: () => void;
  onImported: (name: string) => void;
}) {
  const t = translations[lang];
  const [connected, setConnected] = useState(
    () => isSpotifyConnected() && canReadSpotifyPlaylists()
  );
  const [lists, setLists] = useState<SpotifyPlaylist[] | null>(null);
  const [pick, setPick] = useState('');
  const [link, setLink] = useState(initialLink ?? '');
  const [phase, setPhase] = useState<'idle' | 'reading' | 'matching' | 'done'>('idle');
  const busy = phase === 'reading' || phase === 'matching';
  const dialogRef = useSpotifyDialog(busy ? undefined : onClose);
  const [progress, setProgress] = useState({ done: 0, total: 0 });
  const [result, setResult] = useState<(ImportResult & { total: number; note?: string }) | null>(
    null
  );
  const [error, setError] = useState<string | null>(null);
  const failText = t.pmImportFailed;

  useEffect(() => {
    if (!connected) return;
    listSpotifyPlaylists().then(
      (l) => {
        setLists(l);
        setPick(l[0]?.id ?? '');
      },
      (e) => {
        setError(fill(failText, { err: errorText(t, e) }));
        if (String((e as Error).message).includes('not connected')) setConnected(false);
      }
    );
  }, [connected, failText, t]);

  const run = async (name: string, desc: string, tracks: SpotifyTrack[], note?: string) => {
    setProgress({ done: 0, total: tracks.length });
    setPhase('matching');
    const r = await matchOnYoutube(
      tracks,
      (q) => searchSongsStrict(q, lang),
      (done, total) => setProgress({ done, total })
    );
    const title = name.slice(0, 150);
    if (r.videoIds.length) {
      await createWithTracks(title, desc, 'PRIVATE', r.videoIds, lang);
      onImported(title);
    }
    setResult({ ...r, total: tracks.length, note });
    setPhase('done');
  };

  const guard = async (job: () => Promise<void>) => {
    setError(null);
    try {
      await job();
    } catch (e) {
      const known: Record<string, string> = {
        unsupported: t.pmImportUnsupported,
        amazon: t.pmImportAmazon,
        not_found: t.pmImportNotFound,
        empty: t.pmImportEmpty,
      };
      setError(known[String(e)] ?? fill(failText, { err: errorText(t, e) }));
      setPhase('idle');
    }
  };

  const fromLink = () =>
    guard(async () => {
      const text = link.trim();
      if (isTrackListText(text)) {
        const tracks = parseTrackList(text);
        if (!tracks.length) return setError(t.pmImportEmpty);
        return run(t.pmImportListName, t.pmImportListDesc, tracks);
      }
      setPhase('reading');
      const l = await readPlaylistLink(text);
      const service = SERVICE_NAMES[l.service];
      const note = !l.partial
        ? undefined
        : l.service === 'spotify'
          ? t.pmImportPartialSpotify
          : fill(t.pmImportPartial, { got: l.tracks.length, total: l.total ?? '?', service });
      await run(l.name || service, fill(t.pmImportedFrom, { service }), l.tracks, note);
    });

  const fromAccount = () =>
    guard(async () => {
      const pl = lists?.find((p) => p.id === pick);
      if (!pl) return;
      setPhase('reading');
      const tracks = await spotifyPlaylistTracks(pl.id);
      await run(pl.name || 'Spotify', t.pmSpotifyImportedDesc, tracks);
    });

  return (
    <div className="pm-dialog-backdrop" onClick={busy ? undefined : onClose}>
      <div
        ref={dialogRef}
        tabIndex={-1}
        className="pm-dialog pm-spotify"
        role="dialog"
        aria-label={t.pmImportTitle}
        onClick={(e) => e.stopPropagation()}
      >
        <h3>{t.pmImportTitle}</h3>
        {phase === 'done' && result ? (
          <>
            <p>
              {fill(t.pmSpotifyImportDone, {
                matched: result.videoIds.length,
                total: result.total,
              })}
            </p>
            {result.note && <p className="pm-hint">{result.note}</p>}
            {result.unmatched.length > 0 && (
              <div className="pm-unmatched">
                <span>{t.pmSpotifyNotOnYtm}</span>
                <ul>
                  {result.unmatched.map((e, i) => (
                    <li key={`${e.title}-${i}`}>
                      {e.title} <em>{e.artist}</em>
                    </li>
                  ))}
                </ul>
              </div>
            )}
            <div className="pm-dialog-actions">
              <button className="pm-btn" onClick={onClose}>
                {t.pmCancel}
              </button>
            </div>
          </>
        ) : (
          <>
            <label className="pm-field">
              <span>{t.pmImportLink}</span>
              <textarea
                rows={3}
                value={link}
                disabled={busy}
                spellCheck={false}
                placeholder="https://open.spotify.com/playlist/..."
                onChange={(e) => setLink(e.target.value)}
              />
            </label>
            <p className="pm-hint">{t.pmImportLinkHint}</p>
            {busy && (
              <div className="pm-progress">
                <div style={{ width: `${(progress.done / Math.max(1, progress.total)) * 100}%` }} />
                <span>
                  {phase === 'reading' ? t.pmImportReading : fill(t.pmSpotifyFinding, progress)}
                </span>
              </div>
            )}
            <div className="pm-dialog-actions">
              <button className="pm-btn" disabled={busy} onClick={onClose}>
                {t.pmCancel}
              </button>
              <button
                className="pm-btn pm-btn-accent"
                disabled={!link.trim() || busy}
                onClick={() => void fromLink()}
              >
                {t.pmSpotifyImportGo}
              </button>
            </div>
            <details className="pm-import-account">
              <summary>{t.pmImportFromSpotify}</summary>
              {!connected ? (
                <>
                  <p className="pm-hint">{t.pmSpotifyReadHint}</p>
                  <SpotifyConnect
                    lang={lang}
                    failText={failText}
                    onClose={onClose}
                    onConnected={() => setConnected(true)}
                  />
                </>
              ) : lists === null ? (
                <p className="pm-hint">{t.pmSpotifyLoading}</p>
              ) : lists.length === 0 ? (
                <p className="pm-hint">{t.pmSpotifyNoPlaylists}</p>
              ) : (
                <>
                  <label className="pm-field">
                    <span>{t.pmSpotifyPick}</span>
                    <Select<string>
                      value={pick}
                      onChange={setPick}
                      ariaLabel={t.pmSpotifyPick}
                      options={lists.map((p) => ({ value: p.id, label: `${p.name} (${p.total})` }))}
                    />
                  </label>
                  <div className="pm-dialog-actions">
                    <button
                      className="pm-btn pm-btn-accent"
                      disabled={!pick || busy}
                      onClick={() => void fromAccount()}
                    >
                      {t.pmSpotifyImportGo}
                    </button>
                  </div>
                </>
              )}
            </details>
          </>
        )}
        {error && <p className="pm-error">{error}</p>}
      </div>
    </div>
  );
}
