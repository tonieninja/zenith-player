import { invoke } from '@tauri-apps/api/core';
import { isNativeAudio } from '../audio/engine';
import { ZenithPlugin } from './types';

export const DUCK_LEVEL_KEY = 'zenith_duck_level';
export const DUCK_SENSITIVITY_KEY = 'zenith_duck_sensitivity';

let monitor: DuckMonitor | null = null;
let nativeDuck = false;
// false, gdy Rust nie otworzył mikrofonu; miernik pokaże wtedy brak mikrofonu zamiast ciszy
let nativeStarted: Promise<boolean> = Promise.resolve(false);

function syncNativeDuck() {
  nativeStarted = invoke('zaudio_duck', {
    on: nativeDuck,
    level: getDuckLevel(),
    sensitivity: getDuckSensitivity(),
  }).then(
    () => true,
    () => false
  );
}

export function getDuckLevel(): number {
  const v = Number(localStorage.getItem(DUCK_LEVEL_KEY));
  if (Number.isFinite(v) && v >= 0.05 && v <= 0.5) return v;
  return 0.2;
}

export function setDuckLevel(v: number) {
  localStorage.setItem(DUCK_LEVEL_KEY, String(v));
  if (nativeDuck) syncNativeDuck();
}

export function getDuckSensitivity(): number {
  const v = Number(localStorage.getItem(DUCK_SENSITIVITY_KEY));
  if (Number.isFinite(v) && v >= 0.01 && v <= 0.15) return v;
  return 0.04;
}

export function setDuckSensitivity(v: number) {
  localStorage.setItem(DUCK_SENSITIVITY_KEY, String(v));
  if (nativeDuck) syncNativeDuck();
}

type VolumeSetter = (v: number) => void;

class DuckMonitor {
  private ctx: AudioContext | null = null;
  private analyser: AnalyserNode | null = null;
  private stream: MediaStream | null = null;
  private timer = 0;
  private buf: Uint8Array<ArrayBuffer> | null = null;
  ducking = false;
  level = 0;
  failed = false;
  private stopped = false;

  constructor(
    private getMaster: () => number,
    private setVol: VolumeSetter
  ) {}

  async start() {
    if (this.ctx) return;
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true, video: false });
      if (this.stopped) {
        stream.getTracks().forEach((t) => t.stop());
        return;
      }
      this.stream = stream;
      this.ctx = new AudioContext();
      const src = this.ctx.createMediaStreamSource(this.stream);
      this.analyser = this.ctx.createAnalyser();
      this.analyser.fftSize = 512;
      src.connect(this.analyser);
      this.buf = new Uint8Array(this.analyser.frequencyBinCount);
      this.timer = window.setInterval(this.tick, 100);
    } catch {
      this.failed = true;
      this.stop();
    }
  }

  stop() {
    const wasDucking = this.ducking;
    this.stopped = true;
    window.clearInterval(this.timer);
    this.timer = 0;
    this.stream?.getTracks().forEach((t) => t.stop());
    void this.ctx?.close();
    this.ctx = null;
    this.analyser = null;
    this.stream = null;
    this.ducking = false;
    if (wasDucking) this.setVol(this.getMaster());
  }

  private tick = () => {
    if (!this.analyser || !this.buf || this.stopped) return;
    const buf = this.buf;
    this.analyser.getByteFrequencyData(buf);
    let sum = 0;
    for (let i = 0; i < buf.length; i += 1) sum += buf[i];
    const avg = sum / buf.length / 255;
    this.level = avg;
    const threshold = getDuckSensitivity();
    const targetMaster = this.getMaster();

    if (avg > threshold && !this.ducking) {
      this.ducking = true;
      this.setVol(targetMaster * getDuckLevel());
    } else if (avg < threshold * 0.6 && this.ducking) {
      this.ducking = false;
      this.setVol(targetMaster);
    }
  };
}

export function startDuckMonitor(getMaster: () => number, setVol: VolumeSetter) {
  stopDuckMonitor();
  // przy silniku w Ruście mikrofon i wyciszanie obsługuje Rust, także po zamknięciu UI do zasobnika
  if (isNativeAudio()) {
    nativeDuck = true;
    syncNativeDuck();
    return;
  }
  monitor = new DuckMonitor(getMaster, setVol);
  void monitor.start();
}

export type DuckMeter = { level: number; ducking: boolean; noMic?: boolean };

const NO_MIC: DuckMeter = { level: 0, ducking: false, noMic: true };

// null, gdy plugin jest wyłączony; noMic, gdy jest włączony, ale mikrofonu nie da się słuchać
export async function readDuckMeter(): Promise<DuckMeter | null> {
  if (nativeDuck) {
    if (!(await nativeStarted)) return NO_MIC;
    try {
      const [level, ducking] = await invoke<[number, boolean]>('zaudio_duck_meter');
      return { level, ducking };
    } catch {
      return NO_MIC;
    }
  }
  if (!monitor) return null;
  return monitor.failed ? NO_MIC : { level: monitor.level, ducking: monitor.ducking };
}

export function stopDuckMonitor() {
  if (nativeDuck) {
    nativeDuck = false;
    syncNativeDuck();
  }
  monitor?.stop();
  monitor = null;
}

export const duckOnVoicePlugin: ZenithPlugin = {
  id: 'duck-on-voice',
  name: 'Voice ducking',
  description: 'Lowers music volume when your microphone detects speech (Discord, calls).',
  defaultEnabled: false,
  extra: 'sound',
  onDisable() {
    stopDuckMonitor();
  },
};
