import { invoke } from '@tauri-apps/api/core';

const MAX_VALUE = 1 << 20;
const SECRET = /token|secret|session|password|apikey|api_key|cookie|_pin$|webhook_url/i;
// pamięć podręczna strony głównej odtwarza się z sieci, więc nie zajmuje miejsca w bazie
const SKIP = new Set(['zenith_home_cache_v1']);
// pozycja (co 12 s) i statystyki (co 15 s) jadą do bazy przy najbliższej innej zmianie, bez własnego zapisu
const NO_TRIGGER = new Set(['zenith_queue_pos', 'zenith_listen_stats']);
const dirty = new Map<string, string | null>();
let timer: number | undefined;
let inflight: Promise<unknown> = Promise.resolve();

const mirrored = (k: string) => k.startsWith('zenith') && !SECRET.test(k) && !SKIP.has(k);

function flush() {
  timer = undefined;
  if (dirty.size === 0) return;
  const changes = Object.fromEntries(dirty);
  dirty.clear();
  // kolejny zapis czeka na poprzedni, żeby starsza wartość nie nadpisała nowszej
  inflight = inflight.then(() =>
    invoke('prefs_apply', { changes }).catch(() => {
      for (const [k, v] of Object.entries(changes)) if (!dirty.has(k)) dirty.set(k, v);
    })
  );
}

function mark(k: string, v: string | null, trigger: boolean) {
  dirty.set(k, v != null && v.length > MAX_VALUE ? null : v);
  if (!trigger) return;
  if (timer !== undefined) window.clearTimeout(timer);
  timer = window.setTimeout(flush, 1000);
}

export async function initPrefsMirror(): Promise<void> {
  let saved: Record<string, string>;
  try {
    saved = (await invoke<Record<string, string>>('prefs_load')) || {};
  } catch {
    return;
  }
  for (const [k, v] of Object.entries(saved)) {
    if (mirrored(k) && localStorage.getItem(k) === null) localStorage.setItem(k, v);
  }
  // klucze, których baza jeszcze nie ma (np. duże wartości sprzed 4.11), trafiają tam przy starcie
  for (let i = 0; i < localStorage.length; i++) {
    const k = localStorage.key(i);
    const v = k ? localStorage.getItem(k) : null;
    if (k && v != null && mirrored(k) && saved[k] !== v) mark(k, v, true);
  }
  const proto = Storage.prototype;
  const set = proto.setItem;
  const remove = proto.removeItem;
  proto.setItem = function (this: Storage, k: string, v: string) {
    set.call(this, k, v);
    if (this === localStorage && mirrored(k)) mark(k, String(v), !NO_TRIGGER.has(k));
  };
  proto.removeItem = function (this: Storage, k: string) {
    remove.call(this, k);
    if (this === localStorage && mirrored(k)) mark(k, null, true);
  };
}
