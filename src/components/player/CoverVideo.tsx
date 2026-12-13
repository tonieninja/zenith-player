import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { PlayerAudio } from '../../audio/engine';
import { proxiedId, videoHeight, videoStep } from '../../audio/videoSync';

type Props = {
  audio: PlayerAudio | null;
  trackId: string;
  buffering: boolean;
  /** Obraz na cały ekran, więc jakość dobiera się do ekranu, a nie do kafelka z okładką. */
  full: boolean;
  /** Wideo wybrane ręcznie dla tego utworu: bez czekania, czy utwór nie zostanie przeskoczony. */
  wanted: boolean;
  onShown: (shown: boolean) => void;
  onNone: (trackId: string) => void;
};

// obraz w kafelku ma najwyżej ok. 260 px wysokości przy 16:9
const TILE_PX = 260;

const AUDIO_EVENTS = ['timeupdate', 'play', 'pause', 'waiting', 'canplay', 'ended'];

let avcOk: boolean | null = null;
// WebKitGTK bez gst-libav nie zdekoduje H.264, wtedy Rust wybiera vp9
export const canAvc = () =>
  (avcOk ??= document.createElement('video').canPlayType('video/mp4; codecs="avc1.4d401f"') !== '');

// dźwięk zostaje w silniku audio (crossfade, EQ, gapless), więc wideo jest nieme i tylko goni jego zegar
export function CoverVideo({ audio, trackId, buffering, full, wanted, onShown, onNone }: Props) {
  const ref = useRef<HTMLVideoElement>(null);
  const [hidden, setHidden] = useState(() => document.hidden);
  const [got, setGot] = useState<{ url: string; height: number } | null>(null);
  const url = got?.url;
  const height = videoHeight((full ? screen.height : TILE_PX) * devicePixelRatio);
  const [off, setOff] = useState(false);
  const [shown, setShown] = useState(false);
  const bufferingRef = useRef(buffering);
  bufferingRef.current = buffering;

  useEffect(() => {
    const on = () => setHidden(document.hidden);
    document.addEventListener('visibilitychange', on);
    return () => document.removeEventListener('visibilitychange', on);
  }, []);

  // pyta o obraz dopiero, gdy dźwięk tego utworu już gra, żeby nie konkurować z jego rozwiązywaniem
  useEffect(() => {
    if (!audio || off || got?.height === height || hidden) return;
    let dead = false;
    let asked = false;
    // tuż po zmianie utworu src wskazuje jeszcze poprzedni, więc inne id tu tylko wstrzymuje, a nie wyłącza;
    // próg 4 s sprawia, że przeskoczony utwór nie kosztuje żadnego wywołania /player
    const check = () => {
      if (asked || proxiedId(audio.src) !== trackId) return;
      if (!wanted && !got && (audio.paused || audio.currentTime < 4)) return;
      asked = true;
      invoke<string | null>('zvideo_stream', {
        videoId: trackId,
        maxHeight: height,
        avc: canAvc(),
        moving: false,
      })
        .then((u) => {
          if (dead) return;
          if (u) setGot({ url: u, height });
          // lepsza jakość może się nie udać, a wtedy dalej gra ta, która już jest
          else if (!got) setOff(true);
        })
        .catch(() => !dead && !got && setOff(true));
    };
    check();
    AUDIO_EVENTS.forEach((e) => audio.addEventListener(e, check));
    return () => {
      dead = true;
      AUDIO_EVENTS.forEach((e) => audio.removeEventListener(e, check));
    };
  }, [audio, trackId, off, got, height, wanted, hidden]);

  useEffect(() => {
    const v = ref.current;
    if (!v || !audio || !url || hidden || off) return;
    const tick = () => {
      if (proxiedId(audio.src) !== trackId) return setOff(true);
      const clock = {
        t: audio.currentTime,
        paused: audio.paused,
        buffering: bufferingRef.current,
        rate: audio.playbackRate,
      };
      const s = videoStep(clock, v.currentTime);
      if (v.playbackRate !== s.rate) v.playbackRate = s.rate;
      if (s.seekTo !== null && !v.seeking) v.currentTime = s.seekTo;
      // obraz bywa o ułamek sekundy krótszy niż dźwięk; play() po końcu zacząłby teledysk od nowa
      if (s.play && v.paused && !v.ended) v.play().catch(() => {});
      else if (!s.play && !v.paused) v.pause();
    };
    const onPlaying = () => setShown(true);
    const onError = () => setOff(true);
    v.addEventListener('playing', onPlaying);
    v.addEventListener('error', onError);
    v.muted = true;
    v.src = url;
    // w pauzie przewinięcie i wznowienie przychodzą zdarzeniami audio, więc zegar chodzi tylko w trakcie grania
    let timer = 0;
    const step = () => {
      tick();
      const run = !audio.paused || !v.paused;
      if (run && !timer) timer = window.setInterval(step, 250);
      else if (!run && timer) {
        window.clearInterval(timer);
        timer = 0;
      }
    };
    AUDIO_EVENTS.forEach((e) => audio.addEventListener(e, step));
    step();
    return () => {
      window.clearInterval(timer);
      AUDIO_EVENTS.forEach((e) => audio.removeEventListener(e, step));
      v.removeEventListener('playing', onPlaying);
      v.removeEventListener('error', onError);
      // bez load() WebView2 trzyma dekoder sprzętowy i połączenie z proxy do końca życia elementu
      v.pause();
      v.removeAttribute('src');
      v.load();
    };
  }, [audio, trackId, url, hidden, off]);

  // zmiana samej jakości zostawia obraz na miejscu, inaczej układ skakałby na chwilę do okładki
  useEffect(() => {
    if (hidden || off) setShown(false);
  }, [hidden, off]);

  useEffect(() => {
    if (off) onNone(trackId);
  }, [off, onNone, trackId]);
  useEffect(() => {
    onShown(shown);
  }, [shown, onShown]);
  useEffect(() => () => onShown(false), [onShown]);

  if (hidden || off || !url) return null;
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
