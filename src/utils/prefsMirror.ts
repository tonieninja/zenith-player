import { invoke } from '@tauri-apps/api/core';

const MAX_VALUE = 1 << 20;
const SECRET = /token|secret|session|password|apikey|api_key|cookie|_pin$|webhook_url/i;
// pamięci podręczne (strona główna, nakładka, migawka okna) odtwarzają się same, więc nie idą do bazy
const SKIP = new Set(['zenith_home_cache_v1', 'zenith_overlay_last', 'zenith_ui_snapshot']);
// pozycja (co 12 s) i statystyki (co 15 s) jadą do bazy przy najbliższej innej zmianie, bez własnego zapisu
const NO_TRIGGER = new Set(['zenith_queue_pos']);
const dirty = new Map<string, string | null>();
let timer: number | undefined;
let inflight: Promise<unknown> = Promise.resolve();

// wyniki romanizacji i tłumaczenia z wersji do 4.10 zajmowały miejsce ustawieniom
for (const k of ['zenith_romanized_v2', 'zh_translated_v1']) localStorage.removeItem(k);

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

/** Zamykane okno nie doczeka sekundy opóźnienia, więc reszta zmian idzie do bazy od razu. */
export function flushPrefs(): Promise<unknown> {
  window.clearTimeout(timer);
  flush();
  return inflight;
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
    // zapisane przez starsze wersje: znikają z bazy, a więc i z kopii zapasowej
    else if (SKIP.has(k)) mark(k, null, true);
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
