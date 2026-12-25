import assert from 'node:assert/strict';
import vm from 'node:vm';
import { test } from 'vitest';
import { item, look, store } from './store.mjs';

const plugins = store('store').plugins;
const byId = (id) => plugins.find((p) => p.id === id);

function run(code) {
  const on = {};
  const done = [];
  const kept = {};
  const zenith = {
    on: (e, f) => (on[e] ||= []).push(f),
    log() {},
    player: { next: () => done.push('next'), seek: (s) => done.push(s) },
    storage: { get: (k) => kept[k] ?? null, set: (k, v) => (kept[k] = v) },
  };
  vm.runInNewContext(code, { zenith });
  return { done, emit: (e, v) => on[e].forEach((f) => f(v)) };
}

test('a plugin that does not say what it needs stays out', () => {
  const ok = byId('skip-short');
  assert.throws(() => item('other', ok, 'x'), /must match the folder/);
  assert.throws(
    () => item('skip-short', { ...ok, permissions: ['files'] }, 'x'),
    /unknown permission/
  );
  assert.throws(() => item('skip-short', { ...ok, minZenith: '' }, 'x'), /minZenith/);
});

test('a theme needs a skin Zenith has and two plain colors', () => {
  const { themes } = store('store');
  assert.equal(new Set(themes.map((t) => t.name)).size, themes.length);
  assert.throws(() => look({ ...themes[0], skin: 'winamp' }), /unknown skin/);
  assert.throws(() => look({ ...themes[0], primary: '#FFF' }), /primary/);
  assert.throws(() => look({ ...themes[0], tint: 'red' }), /tint/);
});

test('skip-short skips a skit once and leaves songs alone', () => {
  const p = run(byId('skip-short').code);
  p.emit('track', { id: 'a' });
  p.emit('state', { playing: true, position: 0, duration: 0 });
  p.emit('state', { playing: true, position: 1, duration: 40 });
  p.emit('state', { playing: true, position: 2, duration: 40 });
  p.emit('track', { id: 'b' });
  p.emit('state', { playing: true, position: 1, duration: 200 });
  assert.deepEqual(p.done, ['next']);
});

test('skip-intro-memory repeats your jump and not its own', () => {
  const p = run(byId('skip-intro-memory').code);
  p.emit('track', { id: 'a' });
  p.emit('tick', { position: 1 });
  p.emit('state', { position: 24.6 });
  p.emit('track', { id: 'a' });
  p.emit('state', { position: 24 });
  p.emit('track', { id: 'b' });
  p.emit('tick', { position: 1 });
  p.emit('tick', { position: 2 });
  assert.deepEqual(p.done, [24]);
});
