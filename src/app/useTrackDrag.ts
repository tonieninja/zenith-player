import { useEffect } from 'react';
import type { Track } from '../api/youtube';
import { useLatest } from '../hooks/useLatest';
import { activeSelection } from '../hooks/useSelection';
import { isYouTubeVideoId } from '../utils/covers';
import { edgeScroll, scrollerOf } from '../utils/edgeScroll';
import { listActions } from '../utils/listActions';
import { tracksLabel } from '../utils/playlists';
import { parseCtxTrackAttr } from '../utils/tracks';

const START_PX = 6;
const OPEN_FOLDER_MS = 600;
/** Wartość `data-drop-list` przy Ulubionych; pozostałe listy mają tam klucz z `listActions`. */
export const DROP_FAVORITES = 'favorites';

/**
 * Przeciąganie utworu albo zaznaczonych utworów na listę w pasku bocznym. Na zdarzeniach wskaźnika, bo
 * przeciąganie HTML5 w oknie Tauri na Windows nie działa. Dotyk zostaje przy menu pod przytrzymaniem.
 */
export function useTrackDrag(like: (tracks: Track[]) => void) {
  const likeRef = useLatest(like);
  useEffect(() => {
    let press: { x: number; y: number; row: HTMLElement; id: number } | null = null;
    let drag: { tracks: Track[]; picked: boolean; ghost: HTMLElement } | null = null;
    let over: HTMLElement | null = null;
    let folder: { head: Element; timer: number } | null = null;
    const scroll = edgeScroll();

    const dropOn = (el: HTMLElement | null, tracks: Track[]) => {
      const key = el?.dataset.dropList;
      const target = listActions()?.targets.find((x) => x.key === key);
      if (key === DROP_FAVORITES) return async () => (likeRef.current(tracks), true);
      // playlista z konta nie przyjmie plików z dysku
      const fit = target?.online ? tracks.filter((x) => isYouTubeVideoId(x.id)) : tracks;
      return target && fit.length ? () => target.add(fit) : null;
    };
    const hover = (el: HTMLElement | null) => {
      if (el === over) return;
      over?.classList.remove('is-drop-target');
      over = el;
      over?.classList.add('is-drop-target');
    };
    const waitForFolder = (head: Element | null) => {
      if (head === (folder?.head ?? null)) return;
      window.clearTimeout(folder?.timer);
      folder = head && {
        head,
        timer: window.setTimeout(() => (head as HTMLElement).click(), OPEN_FOLDER_MS),
      };
    };
    const end = () => {
      scroll.stop();
      hover(null);
      waitForFolder(null);
      drag?.ghost.remove();
      document.documentElement.classList.remove('is-track-drag');
      press = null;
      drag = null;
    };
    const begin = (row: HTMLElement) => {
      const sel = row.getAttribute('aria-pressed') === 'true' ? activeSelection() : null;
      const one = parseCtxTrackAttr(row.dataset.ctxTrack);
      const tracks = sel?.tracks() ?? (one ? [one] : []);
      const t = listActions()?.t;
      if (!tracks.length || !t) return null;
      const ghost = document.createElement('div');
      ghost.className = 'track-drag-ghost';
      ghost.textContent =
        tracks.length > 1 ? tracksLabel(tracks.length, t) : tracks[0].title || tracks[0].id;
      document.body.append(ghost);
      document.documentElement.classList.add('is-track-drag');
      return { tracks, picked: !!sel, ghost };
    };

    const onDown = (e: PointerEvent) => {
      end();
      const at = e.target as Element | null;
      const row = at?.closest<HTMLElement>('[data-ctx-track]');
      if (!row || e.button !== 0 || e.pointerType === 'touch') return;
      if (e.ctrlKey || e.metaKey || e.shiftKey || at?.closest('input, [role="slider"]')) return;
      press = { x: e.clientX, y: e.clientY, row, id: e.pointerId };
    };
    const onMove = (e: PointerEvent) => {
      if (!press || e.pointerId !== press.id) return;
      const at = document.elementFromPoint(e.clientX, e.clientY);
      if (!drag) {
        if (Math.hypot(e.clientX - press.x, e.clientY - press.y) < START_PX) return;
        drag = begin(press.row);
        if (!drag) return end();
      }
      drag.ghost.style.transform = `translate(${e.clientX + 14}px, ${e.clientY + 12}px)`;
      const list = at?.closest<HTMLElement>('[data-drop-list]') ?? null;
      hover(dropOn(list, drag.tracks) ? list : null);
      drag.ghost.classList.toggle('is-ready', !!over);
      waitForFolder(at?.closest('.playlist-folder-head[aria-expanded="false"]') ?? null);
      const bar = at?.closest<HTMLElement>('.sidebar');
      if (bar) scroll.at(scrollerOf(at as HTMLElement), e.clientY);
      else scroll.stop();
    };
    const onUp = (e: PointerEvent) => {
      if (!press || e.pointerId !== press.id) return;
      const done = drag;
      const add = done && dropOn(over, done.tracks);
      end();
      if (!done) return;
      // puszczenie nad tym samym wierszem to dla przeglądarki kliknięcie i utwór zacząłby grać
      const swallow = (c: MouseEvent) => {
        c.preventDefault();
        c.stopPropagation();
      };
      window.addEventListener('click', swallow, true);
      window.setTimeout(() => window.removeEventListener('click', swallow, true));
      if (add) void add().then((ok) => ok && done.picked && activeSelection()?.clear());
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || !drag) return;
      e.preventDefault();
      e.stopPropagation();
      end();
    };
    // okładka ma własne przeciąganie obrazka, które zabrałoby wskaźnik
    const onNative = (e: DragEvent) => {
      if ((e.target as Element | null)?.closest?.('[data-ctx-track]')) e.preventDefault();
    };

    window.addEventListener('pointerdown', onDown);
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', end);
    window.addEventListener('blur', end);
    window.addEventListener('keydown', onKey, true);
    window.addEventListener('dragstart', onNative);
    return () => {
      end();
      window.removeEventListener('pointerdown', onDown);
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', end);
      window.removeEventListener('blur', end);
      window.removeEventListener('keydown', onKey, true);
      window.removeEventListener('dragstart', onNative);
    };
  }, [likeRef]);
}
