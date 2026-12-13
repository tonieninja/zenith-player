const API = 'http://127.0.0.1:47815/api/v1';
const arg = (name) => process.argv[process.argv.indexOf(name) + 1];
const uuid = arg('-pluginUUID');
const deck = new WebSocket(`ws://127.0.0.1:${arg('-port')}`);
const send = (event, context, payload) => deck.send(JSON.stringify({ event, context, payload }));

const COMMANDS = {
  play: 'toggle',
  cover: 'toggle',
  prev: 'prev',
  next: 'next',
  like: 'like',
  shuffle: 'shuffle',
  loop: 'loop',
  mute: 'mute',
};
const STEP = { up: 0.05, down: -0.05 };
const DIAL_STEP = 0.02;
const RETRY_MS = 5000;

const shown = new Map();
let token = '';
let link = new AbortController();
/** Ostatni stan z Zenitha; null, gdy nie ma połączenia. */
let now = null;
let status = 'off';
let panel = null;
let cover = { url: null, image: undefined };

const auth = () => ({ Authorization: `Bearer ${token}` });

async function command(cmd, value) {
  const body = JSON.stringify(value === undefined ? { cmd } : { cmd, value });
  const res = await fetch(`${API}/command`, { method: 'POST', headers: auth(), body });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
}

/** Kilka szybkich obrotów idzie od razu po sobie, więc liczy się od już zmienionej głośności. */
function volume(by) {
  if (!now) return Promise.reject(new Error('not connected'));
  now.volume = Math.min(1, Math.max(0, now.volume + by));
  draw();
  return command('volume', now.volume);
}

const press = (action) => (action in STEP ? volume(STEP[action]) : command(COMMANDS[action]));

function drawOne(context, action) {
  if (action === 'play') send('setState', context, { state: now?.playing ? 1 : 0 });
  if (action === 'mute') send('setState', context, { state: now?.muted ? 1 : 0 });
  if (action === 'cover') send('setImage', context, { image: cover.image });
  if (action === 'dial') {
    const level = now ? Math.round(now.volume * 100) : 0;
    send('setFeedback', context, {
      title: now?.track?.title ?? 'Zenith',
      icon: now?.muted ? 'key/muted.svg' : 'key/mute.svg',
      value: now ? `${level}%` : '-',
      indicator: level,
    });
  }
}

const draw = () => shown.forEach((action, context) => drawOne(context, action));

async function loadCover() {
  const url = now?.track?.cover ?? null;
  if (url === cover.url) return;
  cover = { url, image: undefined };
  const own = cover;
  try {
    const res = await fetch(url);
    const type = res.headers.get('content-type') ?? '';
    if (!res.ok || !type.startsWith('image/')) return;
    const data = Buffer.from(await res.arrayBuffer()).toString('base64');
    own.image = `data:${type};base64,${data}`;
    if (own === cover) draw();
  } catch {
    // utwór bez okładki zostaje przy ikonie z manifestu
  }
}

function show(next, word) {
  now = next;
  if (word !== status) {
    status = word;
    tellPanel();
  }
  void loadCover();
  draw();
}

const tellPanel = () => panel && send('sendToPropertyInspector', panel, { status });

async function follow(signal) {
  const res = await fetch(`${API}/events`, { headers: auth(), signal });
  if (!res.ok) return show(null, res.status === 401 ? 'token' : 'off');
  let text = '';
  for await (const part of res.body.pipeThrough(new TextDecoderStream())) {
    text += part;
    const events = text.split('\n\n');
    text = events.pop();
    for (const e of events) {
      const data = e.split('\n').find((l) => l.startsWith('data:'));
      if (data) show(JSON.parse(data.slice(5)), 'on');
    }
  }
  show(null, 'off');
}

async function connect() {
  link.abort();
  link = new AbortController();
  const { signal } = link;
  if (!token) return show(null, 'token');
  while (!signal.aborted) {
    await follow(signal).catch(() => signal.aborted || show(null, 'off'));
    await new Promise((r) => setTimeout(r, RETRY_MS));
  }
}

const refuse = (context) => () => send('showAlert', context);

const on = {
  didReceiveGlobalSettings({ payload }) {
    const given = String(payload.settings.token ?? '').trim();
    if (given === token && status !== 'off') return tellPanel();
    token = given;
    void connect();
  },
  willAppear({ context }, action) {
    shown.set(context, action);
    drawOne(context, action);
  },
  willDisappear: ({ context }) => shown.delete(context),
  keyDown: ({ context }, action) => void press(action).catch(refuse(context)),
  dialDown: ({ context }) => void command('toggle').catch(refuse(context)),
  dialRotate: ({ context, payload }) =>
    void volume(payload.ticks * DIAL_STEP).catch(refuse(context)),
  touchTap: ({ context, payload }) =>
    void command(payload.hold ? 'mute' : 'next').catch(refuse(context)),
  propertyInspectorDidAppear({ context }) {
    panel = context;
    tellPanel();
  },
  propertyInspectorDidDisappear: () => (panel = null),
};

deck.onopen = () => {
  deck.send(JSON.stringify({ event: arg('-registerEvent'), uuid }));
  send('getGlobalSettings', uuid);
};
deck.onmessage = ({ data }) => {
  const e = JSON.parse(data);
  on[e.event]?.(e, e.action?.split('.').pop());
};
// Stream Deck zamknął połączenie: wtyczka bez niego nie ma co robić
deck.onclose = () => process.exit();
