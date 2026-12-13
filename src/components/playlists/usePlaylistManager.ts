import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  addMissingTracks,
  changeCover,
  closeInvites,
  createWithTracks,
  exportPlaylist,
  filterAndSort,
  inviteLink,
  listAllPlaylists,
  loadPlaylistDetails,
  markOwned,
  moveEntry,
  type PlaylistDetails,
  type PlaylistEntry,
  type PlaylistFile,
  type PlaylistKind,
  type PlaylistSort,
  type PlaylistSummary,
  preserveOwned,
  removeEntries,
  samePlaylist,
  updatePlaylistDetails,
} from '../../api/playlistManager';
import { TRANSFER_SAVED } from '../../api/transfer';
import {
  createPlaylist,
  deletePlaylist,
  invalidateLibraryCache,
  type PlaylistPrivacy,
  SessionExpiredError,
  type Track,
} from '../../api/youtube';
import { useLatest } from '../../hooks/useLatest';
import { useReorder } from '../../hooks/useReorder';
import { type Language, translations } from '../../i18n';
import { copyLink } from '../../plugins/copyTrackLink';
import { isTypingEvent } from '../../utils/dom';
import { tracksLabel } from '../../utils/playlists';
import { reorder } from '../../utils/reorder';
import { pushToast } from '../Toast';
import { asTracks, fill } from './format';
import type { PmRowActions } from './PmTrackRow';

export interface PlaylistManagerProps {
  lang: Language;
  ownerName: string | null;
  onImport: () => void;
  onClose: () => void;
  onPlay: (tracks: Track[], index: number, title: string) => void;
  onChanged?: (change?: { deletedId?: string }) => void;
  onSessionExpired?: () => void;
}

export function usePlaylistManager({
  lang,
  ownerName,
  onClose,
  onPlay,
  onChanged,
  onSessionExpired,
  onImport,
}: PlaylistManagerProps) {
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
  const tracksRef = useRef<HTMLDivElement | null>(null);
  const [spotifyOpen, setSpotifyOpen] = useState(false);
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
    const saved = () => void refreshLists();
    window.addEventListener(TRANSFER_SAVED, saved);
    return () => window.removeEventListener(TRANSFER_SAVED, saved);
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
      if (spotifyOpen) return;
      if (confirmDelete) setConfirmDelete(false);
      else if (!dirty) onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose, confirmDelete, spotifyOpen, dirty]);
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
    entries,
    active,
    onPlay,
  });
  // stałe akcje: wiersze w memo renderują się tylko, gdy zmienia się ich własny stan, a nie cała lista
  const rowActions = useMemo<PmRowActions>(
    () => ({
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

  const moveTrack = (from: number, to: number) => {
    // kolejna doczytana strona nadpisałaby zmianę zrobioną w trakcie ładowania
    if (!active?.editable || !details || partial) return;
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

  const { moving, grab, rowClass } = useReorder(tracksRef, entries.length, moveTrack);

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
  return {
    t,
    lists,
    query,
    setQuery,
    sort,
    setSort,
    kind,
    setKind,
    activeId,
    setActiveId,
    details,
    detailState,
    partial,
    form,
    setForm,
    selected,
    setSelected,
    busy,
    confirmDelete,
    setConfirmDelete,
    tracksRef,
    spotifyOpen,
    setSpotifyOpen,
    onImport,
    active,
    dirty,
    shown,
    editableTargets,
    openPlaylist,
    entries,
    mosaic,
    totalSec,
    keyOf,
    saveDetails,
    setCover,
    invite,
    stopInvites,
    createNew,
    duplicate,
    mergeWith,
    doDelete,
    removeSelected,
    addSelectedTo,
    rowActions,
    moving,
    grab,
    rowClass,
    saveExport,
    kinds,
    onPlay,
  };
}

export type PlaylistManagerState = ReturnType<typeof usePlaylistManager>;
