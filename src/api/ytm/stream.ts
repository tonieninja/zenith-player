import { invokeWithTimeout } from './call';
import type { Track } from './types';

const inflightStreams = new Map<string, Promise<string | null>>();

function normalizeStreamUrl(raw: unknown): string | null {
  if (typeof raw !== 'string' || !raw.trim()) return null;
  const line = raw
    .split(/\r?\n/)
    .map((s) => s.trim())
    .find((s) => s.startsWith('http://') || s.startsWith('https://'));
  if (!line) return null;
  if (line.startsWith('http://127.0.0.1/') || line.startsWith('http://localhost/')) {
    return line;
  }
  return line;
}

const STREAM_INVOKE_TIMEOUT_MS = 125_000;

/** Adres utworu; z tytułem i wykonawcą Rust najpierw szuka go w lokalnej bibliotece. */
export async function getAudioStream(
  track: Pick<Track, 'id'> & Partial<Track>,
  fresh = false
): Promise<string | null> {
  const videoId = track.id;
  // plik z dysku też idzie przez Rust, który poda adres do niego
  if (!videoId?.trim() || !/^[\w-]{11}$/.test(videoId)) return null;

  if (!fresh) {
    const existing = inflightStreams.get(videoId);
    if (existing) return existing;
  }

  const { title, artist = '', durationSec } = track;
  const upload = track.upload !== undefined;
  const hint = title ? { title, artist, duration: durationSec ?? null, upload } : null;
  const task: Promise<string | null> = (async () => {
    for (let attempt = 0; attempt < 2; attempt += 1) {
      const started = Date.now();
      try {
        const raw = await invokeWithTimeout<unknown>(
          'track_stream_url',
          { videoId, track: hint, fresh: fresh || null },
          STREAM_INVOKE_TIMEOUT_MS
        );
        return normalizeStreamUrl(raw);
      } catch {
        if (Date.now() - started > 5000) return null;
      }
      if (attempt < 1) {
        await new Promise((r) => setTimeout(r, 400));
      }
    }
    return null;
  })().finally(() => {
    // starsze zapytanie kończące się po nowszym (fresh) nie może skasować jego wpisu
    if (inflightStreams.get(videoId) === task) inflightStreams.delete(videoId);
  });

  inflightStreams.set(videoId, task);
  return task;
}
