import { existsSync, readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { describe, expect, it } from 'vitest';

const DIR = 'streamdeck/me.zenithplayer.control.sdPlugin/';
const manifest = JSON.parse(readFileSync(`${DIR}manifest.json`, 'utf8'));
const code = readFileSync(`${DIR}plugin.js`, 'utf8');
const settle = () => new Promise((r) => setTimeout(r, 20));
const SONG = { title: 'Song', cover: 'https://img/cover.jpg' };

/** Wtyczka z atrapą Stream Decka i Zenitha: co wysłała na klawisze i jakie polecenia dostał Zenith. */
function run({ refuse = 0 } = {}) {
  const sent = [];
  const commands = [];
  let zenith;
  const deck = { send: (m) => sent.push(JSON.parse(m)) };
  const fetch = (url, { headers, body, signal } = {}) => {
    if (url === SONG.cover)
      return Promise.resolve(new Response('jpg', { headers: { 'content-type': 'image/jpeg' } }));
    if (headers.Authorization !== 'Bearer secret')
      return Promise.resolve(new Response('', { status: 401 }));
    if (url.endsWith('/command')) {
      commands.push(JSON.parse(body));
      return Promise.resolve(new Response(null, { status: refuse || 204 }));
    }
    const stream = new ReadableStream({
      start(c) {
        zenith = (s) => c.enqueue(new TextEncoder().encode(s));
        signal.addEventListener('abort', () => c.error(new Error('aborted')));
      },
    });
    return Promise.resolve(new Response(stream));
  };
  const argv = ['node', 'plugin.js', '-port', '1', '-pluginUUID', 'me', '-registerEvent', 'reg'];
  runInNewContext(code, {
    process: { argv, exit: () => undefined },
    WebSocket: function () {
      return deck;
    },
    fetch,
    Buffer,
    TextDecoderStream,
    AbortController,
    setTimeout: () => undefined,
  });
  deck.onopen();
  const event = (name, context, action, payload) =>
    deck.onmessage({
      data: JSON.stringify({
        event: name,
        context,
        action: action && `${manifest.UUID}.${action}`,
        payload,
      }),
    });
  return {
    commands,
    event,
    token: (t) =>
      event('didReceiveGlobalSettings', undefined, undefined, { settings: { token: t } }),
    state: (s) => zenith(`event: now-playing\ndata: ${JSON.stringify(s)}\n\n`),
    part: (s) => zenith(s),
    last: (name, context) => sent.filter((m) => m.event === name && m.context === context).at(-1),
    sent,
  };
}

const playing = { track: SONG, playing: true, muted: false, volume: 0.5 };

describe('Stream Deck plugin', () => {
  it('has every file the manifest points to and ids under its own name', () => {
    const images = manifest.Actions.flatMap((a) => [
      a.Icon,
      ...(a.Encoder ? [a.Encoder.Icon] : []),
      ...a.States.map((s) => s.Image),
    ]);
    for (const i of [manifest.CategoryIcon, ...images])
      expect(existsSync(`${DIR}${i}.svg`), i).toBe(true);
    for (const f of ['icon.png', 'icon@2x.png', manifest.CodePath, manifest.PropertyInspectorPath])
      expect(existsSync(DIR + f), f).toBe(true);
    for (const a of manifest.Actions) expect(a.UUID.startsWith(`${manifest.UUID}.`)).toBe(true);
  });

  it('shows what Zenith plays, also when an event comes in two pieces', async () => {
    const d = run();
    expect(d.sent[0]).toEqual({ event: 'reg', uuid: 'me' });
    d.event('willAppear', 'k1', 'play');
    d.event('willAppear', 'k2', 'cover');
    d.event('willAppear', 'd1', 'dial');
    d.token('secret');
    await settle();
    const text = `event: now-playing\ndata: ${JSON.stringify(playing)}\n\n`;
    d.part(`: ping\n\n${text.slice(0, 40)}`);
    d.part(text.slice(40));
    await settle();
    expect(d.last('setState', 'k1').payload).toEqual({ state: 1 });
    expect(d.last('setImage', 'k2').payload.image).toBe('data:image/jpeg;base64,anBn');
    expect(d.last('setFeedback', 'd1').payload).toMatchObject({ title: 'Song', value: '50%' });
    d.state({ ...playing, track: null, playing: false });
    await settle();
    expect(d.last('setState', 'k1').payload).toEqual({ state: 0 });
    expect(d.last('setImage', 'k2').payload).toEqual({});
  });

  it('every key sends a command and quick turns of the dial add up', async () => {
    const d = run();
    d.token('secret');
    await settle();
    d.state(playing);
    await settle();
    for (const a of manifest.Actions.filter((x) => !x.Controllers))
      d.event('keyDown', 'k', a.UUID.split('.').pop(), {});
    expect(d.commands.map((c) => c.cmd)).toEqual(
      'toggle toggle prev next like shuffle loop mute volume volume'.split(' ')
    );
    d.commands.length = 0;
    d.event('dialRotate', 'd', 'dial', { ticks: 3 });
    d.event('dialRotate', 'd', 'dial', { ticks: 2 });
    expect(d.commands.map((c) => Math.round(c.value * 100))).toEqual([56, 60]);
    d.event('dialRotate', 'd', 'dial', { ticks: 99 });
    expect(d.commands.at(-1).value).toBe(1);
    expect(d.sent.some((m) => m.event === 'showAlert')).toBe(false);
  });

  it('tells the settings about a wrong token and marks a refused command', async () => {
    const d = run({ refuse: 409 });
    d.event('propertyInspectorDidAppear', 'k', 'like');
    d.token('wrong');
    await settle();
    expect(d.last('sendToPropertyInspector', 'k').payload).toEqual({ status: 'token' });
    d.token('secret');
    await settle();
    d.state(playing);
    await settle();
    expect(d.last('sendToPropertyInspector', 'k').payload).toEqual({ status: 'on' });
    d.event('keyDown', 'k', 'like', {});
    await settle();
    expect(d.last('showAlert', 'k')).toBeTruthy();
  });
});
