import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  Download,
  FileUp,
  FolderOpen,
  ListFilter,
  Pencil,
  Plus,
  Tag,
  Trash2,
  X,
} from 'lucide-react';
import type { Track } from '../api/youtube';
import { readFeel, type QueueSortBy } from '../api/feel';
import { allCollections, trackIn, type Collection } from '../api/library';
import { errorText, translations, type Language } from '../i18n';
import { SmartPlaylistDialog } from './SmartPlaylistDialog';
import { ModalOverlay } from './ui/ModalOverlay';
import { PlaysLabel } from './ui/OwnPlays';
import { Select } from './ui/Select';
import { SelectionBar } from './ui/SelectionBar';
import { WindowedList } from './ui/WindowedList';
import { coverAttrs } from '../utils/covers';
import { useLatest } from '../hooks/useLatest';
import { useSelection } from '../hooks/useSelection';
import { isPinned, playlistShelf, syncLibraryPins } from '../utils/playlists';
import { PinButton, pinAndTell } from './SidebarPlaylists';
import { pushToast } from './Toast';

interface LibTrack {
  id: string;
  title: string;
  artist: string;
  album?: string | null;
  durationSec?: number | null;
  cover?: string | null;
  addedAt: number;
  plays: number;
  lastPlayed?: number | null;
  tags: string[];
}

type Sort = 'default' | 'title' | 'artist' | 'plays' | 'recent';

const toTrack = (t: LibTrack): Track => ({
  id: t.id,
  type: 'track',
  title: t.title,
  artist: t.artist,
  album: t.album ?? undefined,
  durationSec: t.durationSec ?? undefined,
  cover: t.cover ?? '',
});

// tyle wierszy wystarcza na pierwszy ekran, a wczytują się wielokrotnie szybciej niż cała biblioteka
const FIRST_ROWS = 200;

/** Nowa kolekcja albo zmiana nazwy; folder to zwykła etykieta grupująca kolekcje w panelu. */
export function CollectionDialog({
  lang,
  initial,
  onDone,
  onClose,
}: {
  lang: Language;
  initial?: Collection;
  onDone: (id: number, name: string) => void;
  onClose: () => void;
}) {
  const t = translations[lang];
  const [name, setName] = useState(initial?.name ?? '');
  const [folder, setFolder] = useState(initial?.folder ?? '');
  const save = () =>
    void invoke<number>('lib_collection_save', { id: initial?.id ?? null, name, folder })
      .then((id) => onDone(id, name.trim()))
      .catch((e) => pushToast(errorText(t, e), 'error'));
  return (
    <ModalOverlay onClick={onClose} onEscape={onClose} testId="collection-dialog">
      <div className="glass-modal-container lib-dialog" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>{initial ? t.libRenameCollection : t.libNewCollection}</h2>
          <button
            type="button"
            className="modal-close-icon"
            aria-label={t.winClose}
            onClick={onClose}
          >
            <X size={26} />
          </button>
        </div>
        <form
          className="modal-body lib-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (name.trim()) save();
          }}
        >
          <input
            autoFocus
            className="lib-input"
            aria-label={t.libCollectionName}
            placeholder={t.libCollectionName}
            value={name}
            maxLength={120}
            onChange={(e) => setName(e.target.value)}
          />
          <input
            className="lib-input"
            aria-label={t.libFolderOptional}
            placeholder={t.libFolderOptional}
            value={folder}
            maxLength={120}
            onChange={(e) => setFolder(e.target.value)}
          />
          <button type="submit" className="np-create-btn" disabled={!name.trim()}>
            {t.libSave}
          </button>
        </form>
      </div>
    </ModalOverlay>
  );
}

export function TagsDialog({
  lang,
  track,
  onClose,
}: {
  lang: Language;
  track: Track;
  onClose: () => void;
}) {
  const t = translations[lang];
  const [tags, setTags] = useState<string[]>([]);
  // zapis kasuje stare tagi i wstawia listę z okna, więc bez udanego odczytu skasowałby wszystkie
  const [loaded, setLoaded] = useState<'loading' | 'ok' | 'failed'>('loading');
  const [known, setKnown] = useState<string[]>([]);
  const [text, setText] = useState('');
  useEffect(() => {
    void invoke<string[]>('lib_track_tags', { videoId: track.id }).then(
      (saved) => {
        setTags((typed) => [...new Set([...saved, ...typed])]);
        setLoaded('ok');
      },
      (e) => {
        setLoaded('failed');
        pushToast(errorText(t, e), 'error');
      }
    );
    void invoke<{ tag: string }[]>('lib_tags').then(
      (l) => setKnown(l.map((x) => x.tag)),
      () => undefined
    );
  }, [track.id, t]);
  const add = (raw: string) => {
    const v = raw.trim().toLowerCase();
    if (v && !tags.includes(v)) setTags([...tags, v]);
    setText('');
  };
  const save = () =>
    loaded === 'ok' &&
    void invoke('lib_set_tags', {
      track: trackIn(track),
      tags: text.trim() ? [...tags, text] : tags,
    })
      .then(() => {
        pushToast(t.libTagsSaved, 'success');
        onClose();
      })
      .catch((e) => pushToast(errorText(t, e), 'error'));
  return (
    <ModalOverlay onClick={onClose} onEscape={onClose} testId="tags-dialog">
      <div className="glass-modal-container lib-dialog" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2 title={track.title}>{t.libTagsFor.replace('{title}', () => track.title)}</h2>
          <button
            type="button"
            className="modal-close-icon"
            aria-label={t.winClose}
            onClick={onClose}
          >
            <X size={26} />
          </button>
        </div>
        <div className="modal-body lib-form">
          <div className="lib-chips">
            {tags.map((g) => (
              <button
                key={g}
                type="button"
                className="lib-chip active"
                onClick={() => setTags(tags.filter((x) => x !== g))}
              >
                {g} <X size={12} />
              </button>
            ))}
          </div>
          <input
            autoFocus
            className="lib-input"
            aria-label={t.libTagPlaceholder}
            placeholder={t.libTagPlaceholder}
            value={text}
            maxLength={40}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' || e.key === ',') {
                e.preventDefault();
                add(text);
              }
            }}
          />
          {known.some((k) => !tags.includes(k)) && (
            <div className="lib-chips">
              {known
                .filter((k) => !tags.includes(k))
                .slice(0, 24)
                .map((k) => (
                  <button key={k} type="button" className="lib-chip" onClick={() => add(k)}>
                    {k}
                  </button>
                ))}
            </div>
          )}
          <button type="button" className="np-create-btn" disabled={loaded !== 'ok'} onClick={save}>
            {t.libSave}
          </button>
        </div>
      </div>
    </ModalOverlay>
  );
}

type View = { kind: 'all' } | { kind: 'collection'; id: number } | { kind: 'tag'; tag: string };

export function LocalLibrary({
  lang,
  start,
  onClose,
  onPlay,
}: {
  lang: Language;
  /** Kolekcja, od której zaczyna, gdy otwiera ją przypięta pozycja. */
  start?: number;
  onClose: () => void;
  onPlay: (tracks: Track[], index: number, title: string) => void;
}) {
  const t = translations[lang];
  const [cols, setCols] = useState<Collection[]>([]);
  const [tags, setTags] = useState<{ tag: string; count: number }[]>([]);
  const [view, setView] = useState<View>(() =>
    start === undefined ? { kind: 'all' } : { kind: 'collection', id: start }
  );
  const pinned = playlistShelf.useValue();
  const [search, setSearch] = useState('');
  const [sort, setSort] = useState<Sort>('default');
  const [rows, setRows] = useState<LibTrack[]>([]);
  const [dialog, setDialog] = useState<'new' | 'smart' | Collection | null>(null);
  const [tagging, setTagging] = useState<Track | null>(null);
  // kosz kasuje kolekcję bez cofnięcia, więc pierwszy klik tylko uzbraja go na 3 s
  const [armedDelete, setArmedDelete] = useState<number | null>(null);
  useEffect(() => {
    if (armedDelete === null) return;
    const id = window.setTimeout(() => setArmedDelete(null), 3000);
    return () => window.clearTimeout(id);
  }, [armedDelete]);

  const refreshSide = useCallback(() => {
    void allCollections().then((all) => {
      setCols(all);
      syncLibraryPins(all);
    });
    void invoke<{ tag: string; count: number }[]>('lib_tags').then(setTags, () => undefined);
  }, []);
  const current = view.kind === 'collection' ? cols.find((c) => c.id === view.id) : undefined;
  const rule = current?.rule;
  const [rowsFailed, setRowsFailed] = useState(false);
  const rowsReq = useRef(0);
  const loadRows = useCallback(
    (firstPage: boolean) => {
      // wolniejsza odpowiedź na wcześniejszy znak nie może nadpisać wyników nowszego wyszukiwania
      const req = ++rowsReq.current;
      const fetchRows = async (limit: number | null) => {
        const r = await invoke<LibTrack[]>('lib_query', {
          query: {
            collection: view.kind === 'collection' ? view.id : null,
            tag: view.kind === 'tag' ? view.tag : null,
            search: search || null,
            sort: sort === 'default' ? null : sort,
            limit,
          },
        });
        if (req !== rowsReq.current) return false;
        setRows(r);
        setRowsFailed(false);
        return r.length === limit;
      };
      void fetchRows(firstPage ? FIRST_ROWS : null)
        .then((more) => more && fetchRows(null))
        .catch(() => {
          if (req !== rowsReq.current) return;
          setRows([]);
          setRowsFailed(true);
        });
    },
    [view, search, sort]
  );
  // po zmianie wiersza cała lista naraz: skrócona na chwilę do pierwszej strony zgubiłaby przewinięcie
  const refreshRows = useCallback(() => loadRows(false), [loadRows]);
  useEffect(refreshSide, [refreshSide]);
  useEffect(() => loadRows(true), [loadRows]);

  // reguła z tempem albo gatunkiem zna tylko utwory już sprawdzone, resztę sprawdza się na życzenie
  const smartId = rule && (rule.bpm || rule.genre) ? current.id : null;
  const [pending, setPending] = useState<Track[]>([]);
  const [checking, setChecking] = useState<{ done: number; total: number } | null>(null);
  const checkRun = useRef(0);
  const loadPending = useCallback(
    (id: number) =>
      invoke<LibTrack[]>('lib_smart_pending', { id }).then(
        (l) => l.map(toTrack),
        () => []
      ),
    []
  );
  const stopCheck = useCallback(() => {
    checkRun.current++;
    setChecking(null);
  }, []);
  const refreshRowsRef = useLatest(refreshRows);
  const check = async (id: number, part: Track[]) => {
    const run = ++checkRun.current;
    const stopped = () => run !== checkRun.current;
    const want: QueueSortBy[] = rule?.bpm ? ['tempo'] : [];
    if (rule?.genre) want.push('genre');
    let done = 0;
    setChecking({ done, total: part.length });
    const step = () => {
      if (stopped()) return;
      setChecking({ done: ++done, total: part.length });
      if (done % 5 === 0) refreshRowsRef.current();
    };
    await readFeel(part, want, step, stopped);
    if (stopped()) return;
    setChecking(null);
    refreshRowsRef.current();
    setPending(await loadPending(id));
  };
  const checkRef = useLatest(check);
  // zapisana właśnie reguła sprawdza utwory sama, bo inaczej nowa lista byłaby pusta
  const savedRule = useRef<number | null>(null);
  useEffect(() => {
    setPending([]);
    if (smartId === null) return;
    let gone = false;
    void loadPending(smartId).then((l) => {
      if (gone) return;
      setPending(l);
      if (savedRule.current === smartId && l.length) void checkRef.current(smartId, l);
      savedRule.current = null;
    });
    return () => {
      gone = true;
      stopCheck();
    };
  }, [smartId, view, loadPending, checkRef, stopCheck]);

  const importM3u = () =>
    void invoke<{ id: number | null; name: string; added: number; total: number } | null>(
      'm3u_import'
    ).then(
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
        refreshSide();
        setView({ kind: 'collection', id: r.id });
      },
      (e) => pushToast(errorText(t, e), 'error')
    );

  // eksport bierze całą kolekcję, a nie wiersze przefiltrowane wyszukiwaniem
  const exportM3u = (c: Collection) =>
    void invoke<LibTrack[]>('lib_query', {
      query: { collection: c.id, tag: null, search: null, sort: null, limit: null },
    })
      .then((all) =>
        invoke<string>('m3u_export', { name: c.name, tracks: all.map((r) => trackIn(toTrack(r))) })
      )
      .then(
        (path) =>
          pushToast(
            t.pmExportSaved.replace('{path}', () => path),
            'success',
            6000
          ),
        (e) => pushToast(errorText(t, e), 'error')
      );

  const title =
    view.kind === 'collection'
      ? (current?.name ?? '')
      : view.kind === 'tag'
        ? `#${view.tag}`
        : t.libAllSaved;
  const folders = [...new Set(cols.map((c) => c.folder))];
  const tracks = useMemo(() => rows.map(toTrack), [rows]);
  const sel = useSelection(tracks);
  const removeFrom = (id: number, ids: string[]) =>
    ids
      .reduce<Promise<unknown>>(
        (done, videoId) => done.then(() => invoke('lib_collection_remove', { id, videoId })),
        Promise.resolve()
      )
      .catch((e) => pushToast(errorText(t, e), 'error'))
      .then(() => {
        refreshRows();
        refreshSide();
      });

  return (
    <ModalOverlay
      // okna tagów i kolekcji są portalem w tym drzewie, więc ich tło też by tu trafiało
      onClick={(e) => e.target === e.currentTarget && onClose()}
      onEscape={sel.tracks.length ? sel.clear : onClose}
      testId="local-library"
    >
      <div className="glass-modal-container local-lib" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>{t.libMine}</h2>
          <button
            type="button"
            className="modal-close-icon"
            aria-label={t.winClose}
            onClick={onClose}
          >
            <X size={26} />
          </button>
        </div>
        <div className="local-lib-body">
          <aside className="local-lib-side">
            <button
              type="button"
              className={`local-lib-nav${view.kind === 'all' ? ' active' : ''}`}
              onClick={() => setView({ kind: 'all' })}
            >
              {t.libAllSaved}
            </button>
            {folders.map((f) => (
              <div key={f || '-'} className="local-lib-group">
                {f && (
                  <div className="local-lib-folder">
                    <FolderOpen size={14} /> {f}
                  </div>
                )}
                {cols
                  .filter((c) => c.folder === f)
                  .map((c) => (
                    <button
                      key={c.id}
                      type="button"
                      className={`local-lib-nav${view.kind === 'collection' && view.id === c.id ? ' active' : ''}`}
                      onClick={() => setView({ kind: 'collection', id: c.id })}
                      onDoubleClick={() => setDialog(c)}
                    >
                      <span>{c.name}</span>
                      {c.rule ? (
                        <ListFilter size={13} aria-label={t.smartLabel} />
                      ) : (
                        <span className="local-lib-count">{c.count}</span>
                      )}
                    </button>
                  ))}
              </div>
            ))}
            <button
              type="button"
              className="local-lib-nav local-lib-add"
              onClick={() => setDialog('new')}
            >
              <Plus size={14} /> {t.libNewCollection}
            </button>
            <button
              type="button"
              className="local-lib-nav local-lib-add"
              onClick={() => setDialog('smart')}
            >
              <ListFilter size={14} /> {t.smartNew}
            </button>
            <button type="button" className="local-lib-nav local-lib-add" onClick={importM3u}>
              <FileUp size={14} /> {t.libImportM3u}
            </button>
            {tags.length > 0 && <div className="local-lib-folder">{t.libTags}</div>}
            <div className="lib-chips">
              {tags.map((g) => (
                <button
                  key={g.tag}
                  type="button"
                  className={`lib-chip${view.kind === 'tag' && view.tag === g.tag ? ' active' : ''}`}
                  onClick={() => setView({ kind: 'tag', tag: g.tag })}
                >
                  {g.tag} <span className="local-lib-count">{g.count}</span>
                </button>
              ))}
            </div>
          </aside>
          <section className="local-lib-main">
            <div className="local-lib-toolbar">
              <h3>{title}</h3>
              <input
                data-find=""
                className="lib-input"
                aria-label={t.libSearch}
                placeholder={t.libSearch}
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
              <Select<Sort>
                value={sort}
                ariaLabel={t.libSort}
                onChange={setSort}
                options={[
                  {
                    value: 'default',
                    label: rule
                      ? t.smartOrder
                      : view.kind === 'collection'
                        ? t.libSortOrder
                        : t.libSortAdded,
                  },
                  { value: 'title', label: t.libSortTitle },
                  { value: 'artist', label: t.libSortArtist },
                  { value: 'plays', label: t.libSortPlays },
                  { value: 'recent', label: t.libSortRecent },
                ]}
              />
              {current && (rule ? rows.length : current.count) > 0 && (
                <button
                  type="button"
                  className="np-cancel-btn"
                  aria-label={t.libExportM3u}
                  title={t.libExportM3u}
                  onClick={() => exportM3u(current)}
                >
                  <Download size={16} />
                </button>
              )}
              {current && (
                <PinButton
                  className="np-cancel-btn"
                  on={isPinned(pinned, `lib:${current.id}`)}
                  onClick={() =>
                    pinAndTell(
                      {
                        id: `lib:${current.id}`,
                        type: 'playlist',
                        title: current.name,
                        artist: t.libMine,
                        cover: '',
                      },
                      t
                    )
                  }
                  t={t}
                />
              )}
              {current && (
                <button
                  type="button"
                  className="np-cancel-btn"
                  aria-label={rule ? t.smartEdit : t.libRenameCollection}
                  title={rule ? t.smartEdit : t.libRenameCollection}
                  onClick={() => setDialog(current)}
                >
                  <Pencil size={16} />
                </button>
              )}
              {current && (
                <button
                  type="button"
                  className={'np-cancel-btn' + (armedDelete === current.id ? ' is-armed' : '')}
                  aria-label={
                    armedDelete === current.id ? t.libDeleteConfirm : t.libDeleteCollection
                  }
                  title={armedDelete === current.id ? t.libDeleteConfirm : t.libDeleteCollection}
                  onClick={() => {
                    if (armedDelete !== current.id) return setArmedDelete(current.id);
                    setArmedDelete(null);
                    void invoke('lib_collection_delete', { id: current.id }).then(
                      () => {
                        setView({ kind: 'all' });
                        refreshSide();
                      },
                      (e) => pushToast(errorText(t, e), 'error')
                    );
                  }}
                >
                  <Trash2 size={16} />
                </button>
              )}
            </div>
            {smartId !== null && (pending.length > 0 || checking) && (
              <div className="smart-pending" role="status">
                <span>
                  {checking
                    ? t.queueSortProgress
                        .replace('{done}', String(checking.done))
                        .replace('{total}', String(checking.total))
                    : t.smartPending.replace('{n}', String(pending.length))}
                </span>
                <button
                  type="button"
                  className="np-cancel-btn"
                  title={checking ? undefined : t.smartCheckNote}
                  onClick={() => {
                    if (!checking) return void check(smartId, pending);
                    stopCheck();
                    refreshRows();
                    void loadPending(smartId).then(setPending);
                  }}
                >
                  {checking ? t.smartStop : t.smartCheck}
                </button>
              </div>
            )}
            {rows.length === 0 ? (
              <p className="plugin-desc local-lib-empty">
                {rowsFailed ? t.libraryLoadError : rule ? t.smartEmpty : t.libLocalEmpty}
              </p>
            ) : (
              <WindowedList
                // nowy widok zaczyna od góry, a nie tam, gdzie stał poprzedni
                key={title + sort}
                className="local-lib-list"
                role="list"
                scrollSelf
                count={rows.length}
                onClickCapture={sel.onClickCapture}
                renderRow={(i) => {
                  const r = rows[i];
                  return (
                    <div key={r.id} role="listitem" className="local-lib-row">
                      <button
                        type="button"
                        className="local-lib-play"
                        {...sel.row(i)}
                        onClick={() => onPlay(tracks, i, title)}
                      >
                        <img alt="" loading="lazy" {...coverAttrs(tracks[i], 'thumb')} />
                        <span className="local-lib-text">
                          <span className="local-lib-title">{r.title}</span>
                          <span className="local-lib-artist">
                            {r.artist}
                            {r.tags.map((g) => (
                              <span key={g} className="local-lib-tag">
                                #{g}
                              </span>
                            ))}
                          </span>
                        </span>
                        <PlaysLabel plays={r.plays} last={r.lastPlayed ?? null} />
                      </button>
                      <button
                        type="button"
                        className="local-lib-icon"
                        aria-label={t.libEditTags}
                        title={t.libEditTags}
                        onClick={() => setTagging(tracks[i])}
                      >
                        <Tag size={15} />
                      </button>
                      {current && !rule && (
                        <button
                          type="button"
                          className="local-lib-icon"
                          aria-label={t.libRemoveFromCollection}
                          title={t.libRemoveFromCollection}
                          onClick={() => void removeFrom(current.id, [r.id])}
                        >
                          <X size={15} />
                        </button>
                      )}
                    </div>
                  );
                }}
              />
            )}
            <SelectionBar
              sel={sel}
              inline
              onAdded={refreshSide}
              remove={
                current && !rule
                  ? {
                      label: t.libRemoveFromCollection,
                      run: (picked) =>
                        removeFrom(
                          current.id,
                          picked.map((x) => x.id)
                        ),
                    }
                  : undefined
              }
            />
          </section>
        </div>
      </div>
      {dialog && (dialog === 'smart' || (dialog !== 'new' && dialog.rule)) && (
        <SmartPlaylistDialog
          lang={lang}
          initial={dialog === 'smart' ? undefined : dialog}
          onClose={() => setDialog(null)}
          onDone={(id) => {
            setDialog(null);
            savedRule.current = id;
            // widok po liście, bo sprawdzanie bierze z niej zmienioną regułę
            void allCollections().then((all) => {
              setCols(all);
              setView({ kind: 'collection', id });
            });
          }}
        />
      )}
      {dialog && dialog !== 'smart' && (dialog === 'new' || !dialog.rule) && (
        <CollectionDialog
          lang={lang}
          initial={dialog === 'new' ? undefined : dialog}
          onClose={() => setDialog(null)}
          onDone={(id) => {
            setDialog(null);
            refreshSide();
            setView({ kind: 'collection', id });
          }}
        />
      )}
      {tagging && (
        <TagsDialog
          lang={lang}
          track={tagging}
          onClose={() => {
            setTagging(null);
            refreshRows();
            refreshSide();
          }}
        />
      )}
    </ModalOverlay>
  );
}
