import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { findVideoTwin, type Track } from '../../api/youtube';
import type { PlayerAudio } from '../../audio/engine';
import { songMarks } from '../../audio/marks';
import { proxiedId, videoHeight } from '../../audio/videoSync';
import { currentLang } from '../../i18n';
import { reducedMotion } from '../../utils/motion';
import { canAvc } from './CoverVideo';

const LOOP_S = 8;
const KEEP = 60;
// teledysk utworu; null to utwór bez teledysku, o który nie ma co pytać drugi raz
const videoOf = new Map<string, string | null>();

/** Początek pętli: najczęściej odtwarzany moment. Początek i koniec filmu to zwykle napisy, więc odpadają. */
export function loopStart(heat: [number, number][], duration: number): number {
  const from = Math.min(12, duration * 0.1);
  const to = Math.max(from, duration - 12 - LOOP_S);
  const [best] = heat.filter(([t]) => t >= from && t <= to).sort((a, b) => b[1] - a[1]);
  return best?.[0] ?? Math.min(to, duration * 0.35);
}

const stream = (videoId: string, maxHeight: number) =>
  invoke<string | null>('zvideo_stream', { videoId, maxHeight, avc: canAvc(), moving: true });

/** Obraz samego utworu, a gdy to samo zdjęcie, jego teledysku. */
async function findLoop(track: Track, height: number) {
  const known = videoOf.get(track.id);
  if (known === null) return null;
  let id = known ?? track.id;
  let url = await stream(id, height);
  if (!url && !known) {
    id = (await findVideoTwin(track, currentLang()))?.id ?? '';
    url = id ? await stream(id, height) : null;
  }
  videoOf.set(track.id, url ? id : null);
  if (videoOf.size > KEEP) videoOf.delete(videoOf.keys().next().value!);
  if (!url) return null;
  const marks = await songMarks(id).catch(() => null);
  return { url, heat: marks?.heat ?? [] };
}

type Props = { audio: PlayerAudio | null; track: Track; playing: boolean };

/** Niema pętla z teledysku w miejscu okładki. */
export function CoverLoop({ audio, track, playing }: Props) {
  const ref = useRef<HTMLVideoElement>(null);
  const [hidden, setHidden] = useState(() => document.hidden);
  const [loop, setLoop] = useState<Awaited<ReturnType<typeof findLoop>>>(null);
  const [shown, setShown] = useState(false);

  useEffect(() => {
    const on = () => setHidden(document.hidden);
    document.addEventListener('visibilitychange', on);
    return () => document.removeEventListener('visibilitychange', on);
  }, []);

  useEffect(() => {
    if (!audio || loop || hidden || reducedMotion()) return;
    let dead = false;
    // przeskoczony utwór nie kosztuje żadnego zapytania, a dźwięk nie konkuruje z obrazem o start
    const check = () => {
      if (audio.paused || audio.currentTime < 4 || proxiedId(audio.src) !== track.id) return;
      audio.removeEventListener('timeupdate', check);
      const box = document.querySelector('.player-view-cover-wrap')?.clientHeight ?? 480;
      findLoop(track, Math.min(720, videoHeight(box * devicePixelRatio))).then(
        (got) => !dead && setLoop(got),
        () => undefined
      );
    };
    audio.addEventListener('timeupdate', check);
    return () => {
      dead = true;
      audio.removeEventListener('timeupdate', check);
    };
  }, [audio, track, loop, hidden]);

  useEffect(() => {
    const v = ref.current;
    if (!v || !loop) return;
    let at = 0;
    const begin = () => {
      if (!Number.isFinite(v.duration)) return setLoop(null);
      at = loopStart(loop.heat, v.duration);
      v.currentTime = at;
    };
    const step = () => {
      if (v.seeking || !at) return;
      if (v.currentTime >= at + LOOP_S || v.currentTime < at - 1) v.currentTime = at;
      else setShown(true);
    };
    const fail = () => setLoop(null);
    v.addEventListener('loadedmetadata', begin);
    v.addEventListener('timeupdate', step);
    v.addEventListener('error', fail);
    v.muted = true;
    v.src = loop.url;
    return () => {
      setShown(false);
      v.removeEventListener('loadedmetadata', begin);
      v.removeEventListener('timeupdate', step);
      v.removeEventListener('error', fail);
      // bez load() WebView2 trzyma dekoder sprzętowy i połączenie z proxy do końca życia elementu
      v.pause();
      v.removeAttribute('src');
      v.load();
    };
  }, [loop, hidden]);

  useEffect(() => {
    const v = ref.current;
    if (!v || !loop) return;
    if (playing) v.play().catch(() => undefined);
    else v.pause();
  }, [playing, loop, hidden]);

  if (hidden || !loop) return null;
  return (
    <video
      ref={ref}
      className={`player-view-cover-video${shown ? ' is-shown' : ''}`}
      muted
      playsInline
      disablePictureInPicture
      disableRemotePlayback
      preload="auto"
      aria-hidden="true"
    />
  );
}
