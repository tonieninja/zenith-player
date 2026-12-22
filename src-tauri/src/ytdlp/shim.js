// To, co qjs ma, a sam silnik nie: bez structuredClone yt-dlp nie rozwiązuje podpisów odtwarzacza.
globalThis.console = { log: (text) => { __native('print', String(text)); } };
globalThis.structuredClone = (value) => {
  const done = new Map();
  const copy = (v) => {
    if (typeof v === 'function' || typeof v === 'symbol') throw new TypeError('could not be cloned');
    if (Object(v) !== v) return v;
    if (done.has(v)) return done.get(v);
    if (v instanceof Date) return new Date(v);
    if (v instanceof RegExp) return new RegExp(v.source, v.flags);
    const out = Array.isArray(v) ? new Array(v.length) : v instanceof Map ? new Map() : v instanceof Set ? new Set() : {};
    done.set(v, out);
    if (v instanceof Map) v.forEach((x, k) => out.set(copy(k), copy(x)));
    else if (v instanceof Set) v.forEach((x) => out.add(copy(x)));
    else for (const k of Object.keys(v)) out[k] = copy(v[k]);
    return out;
  };
  return copy(value);
};
