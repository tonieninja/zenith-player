// Strona działa bez JS; skrypt dobiera przycisk do systemu i odgrywa animacje, które pokazują aplikację w ruchu.
(() => {
  document.documentElement.classList.add('js');

  const $ = (s) => document.querySelector(s);
  const el = (tag, props) => Object.assign(document.createElement(tag), props);
  const row = (os) => $(`.files tr[data-os="${os}"]`);
  const link = (os) => row(os)?.querySelector('a[data-asset]');
  const size = (os) => row(os)?.querySelector('[data-size]')?.textContent.trim() || '';
  const join = (...parts) => parts.filter(Boolean).join(' · ');

  // menu języków zamyka się jak każde inne: klik obok albo Escape
  const langs = $('.langs');
  addEventListener('click', (e) => langs.contains(e.target) || langs.removeAttribute('open'));
  langs.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape') return;
    langs.removeAttribute('open');
    langs.querySelector('summary').focus();
  });

  // reszta dotyczy tylko strony głównej; teksty przycisków wpisuje build w języku strony
  const strings = $('#text');
  if (!strings) return;
  const t = JSON.parse(strings.textContent);
  const version = $('[data-version]').textContent.trim();
  const get = $('.get-row');
  const svg = get.querySelector('svg');

  // system z UA ustala skrypt w <head>; Chromium ma w UA zawsze x64, więc architekturę zdradza dopiero userAgentData
  const guess = document.documentElement.dataset.os;
  async function detect() {
    if (guess !== 'windows-x64' && guess !== 'linux') return guess;
    const h = await navigator.userAgentData
      ?.getHighEntropyValues(['architecture', 'bitness'])
      .catch(() => null);
    if (h?.architecture === 'arm' && h.bitness === '64') return `${guess.split('-')[0]}-arm`;
    if (guess === 'windows-x64' && h?.architecture === 'x86' && h.bitness === '32')
      return 'windows-x86';
    return guess;
  }

  function button(a, label, cls = 'btn') {
    const b = el('a', { className: cls, href: a.href });
    b.append(svg.cloneNode(true), el('span', { textContent: label }));
    return b;
  }

  function copyButton(btn, text) {
    const label = btn.textContent;
    btn.hidden = false;
    btn.addEventListener('click', () =>
      navigator.clipboard.writeText(text()).then(() => {
        btn.textContent = t.copied;
        setTimeout(() => (btn.textContent = label), 1600);
      })
    );
  }

  // warianty o innej wysokości (telefon, Linux, macOS) są w HTML i pokazuje je CSS, więc tu nic nie przeskakuje
  copyButton($('.get .copy-link'), () => location.href.split('#')[0]);
  detect().then((os) => {
    if (!os || os === 'phone') return;
    const here = (o) => row(o)?.classList.add('here');
    if (os.startsWith('linux')) {
      // architektura z userAgentData przychodzi po malowaniu; dopisek ARM64 w opisie pokazuje CSS
      document.documentElement.dataset.os = os;
      const files = ['deb', 'rpm', 'appimage'].map((k) => `${os}-${k}`);
      document.querySelectorAll('.get-row.linux a').forEach((a, i) => {
        a.href = link(files[i]).href;
        a.querySelector('[data-size]').textContent = size(files[i]);
      });
      files.forEach(here);
      return;
    }
    const a = link(os);
    if (!a) return;
    const [label, kind, sys] = t.os[os];
    get.replaceChildren(button(a, label));
    $('[data-get-spec]').textContent = join(`v${version}`, kind, size(os), sys);
    here(os);
  });

  const cmd = $('.cmd code');
  if (cmd) copyButton($('.cmd .copy'), () => cmd.textContent.replace(/\s+/g, ' ').trim());

  // WCAG 2.2.2: film i linijki ruszają same, więc jeden przycisk je wstrzymuje; przy ograniczonym ruchu stoją
  let moving = !matchMedia('(prefers-reduced-motion: reduce)').matches;
  const onMotion = [];
  // demo poza ekranem nie musi dekodować filmu ani zmieniać DOM co klatkę
  const onScreen = new Map();
  const watch = new IntersectionObserver((entries) => {
    entries.forEach((e) => onScreen.set(e.target, e.isIntersecting));
    onMotion.forEach((f) => f());
  });
  const shown = (n) => onScreen.get(n) !== false;
  const video = $('.photo video');
  // film ma preload="none": telefon, który i tak nie pobierze aplikacji, zostaje przy samym plakacie
  const play = () => guess !== 'phone' && video.play().catch(() => {});
  if (video) {
    const toggle = el('button', { type: 'button', className: 'copy motion' });
    const label = () => (toggle.textContent = moving ? t.pause : t.play);
    onMotion.push(label, () => (moving && shown(video) ? play() : video.pause()));
    toggle.addEventListener('click', () => {
      moving = !moving;
      onMotion.forEach((f) => f());
    });
    label();
    video.after(toggle);
    if (moving) play();
    // iOS w trybie oszczędzania baterii blokuje autoplay, a play() przechodzi dopiero po pierwszym geście
    addEventListener('pointerdown', () => moving && shown(video) && play(), { once: true });
    watch.observe(video);
  }

  // demo tekstu: 4 linijki po 8 ćwierćnut; bez dźwięku płynie samo, z dźwiękiem zegarem jest karta dźwiękowa
  const BEAT = 0.56;
  const LINE = 8 * BEAT;
  const lines = [...document.querySelectorAll('.lyrics li')].map((li, i) => ({
    li,
    start: i * LINE,
    time: li.querySelector('time'),
    words: [...li.querySelectorAll('.w')].map((node) => ({
      node,
      at: node.dataset.at * BEAT,
      len: node.dataset.len * BEAT,
    })),
  }));
  const LENGTH = lines.length * LINE;
  const REST = 1.6;
  const box = lines[0].li.parentElement;
  const listen = $('[data-demo]');
  const stamp = (s) =>
    `[${String(Math.floor(s / 60)).padStart(2, '0')}:${(s % 60).toFixed(2).padStart(5, '0')}]`;

  // [dźwięk MIDI, ćwierćnuty]; każda fraza leci dwa razy, tak jak w słowach
  const TUNE = [
    [
      [65, 1],
      [67, 1],
      [69, 1],
      [65, 1],
    ],
    [
      [69, 1],
      [70, 1],
      [72, 2],
    ],
    [
      [72, 0.5],
      [74, 0.5],
      [72, 0.5],
      [70, 0.5],
      [69, 1],
      [65, 1],
    ],
    [
      [65, 1],
      [60, 1],
      [65, 2],
    ],
  ].flatMap((phrase) => [...phrase, ...phrase]);

  let sound = null;
  let clock = 0;
  let last = performance.now();
  let raf = 0;

  /** Pozytywka: sinus z dwoma alikwotami i szybkim wybrzmieniem. */
  function pluck({ ctx, out }, midi, when, level) {
    const hz = 440 * 2 ** ((midi - 69) / 12);
    for (const [k, share, fade] of [
      [1, 1, 1.5],
      [2, 0.35, 0.8],
      [5.4, 0.08, 0.25],
    ]) {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.frequency.value = hz * k;
      gain.gain.setValueAtTime(level * share, when);
      gain.gain.exponentialRampToValueAtTime(0.0001, when + fade);
      osc.connect(gain).connect(out);
      osc.start(when);
      osc.stop(when + fade);
    }
  }

  function silence() {
    if (!sound) return;
    const { ctx } = sound;
    sound = null;
    listen.textContent = t.demoPlay;
    ctx.close().catch(() => {});
  }

  /** Gra od podanej sekundy do końca; to kanon, więc drugi głos wchodzi dwie linijki później, oktawę niżej. */
  function playFrom(at) {
    silence();
    const ctx = new AudioContext();
    const out = ctx.createGain();
    out.gain.value = 0.22;
    out.connect(ctx.destination);
    const zero = ctx.currentTime + 0.08 - at;
    sound = { ctx, out, zero };
    for (const [shift, octave, level] of [
      [0, 0, 1],
      [LINE * 2, -12, 0.5],
    ]) {
      let beat = shift;
      for (const [midi, len] of TUNE) {
        if (beat >= at - 0.01 && beat < LENGTH) pluck(sound, midi + octave, zero + beat, level);
        beat += len * BEAT;
      }
    }
    listen.textContent = t.demoStop;
    run();
  }

  const paint = () => {
    const current = Math.min(Math.floor(clock / LINE), lines.length - 1);
    lines.forEach((l, i) => {
      const local = clock - l.start;
      l.li.classList.toggle('now', i === current);
      l.li.classList.toggle('done', i < current);
      l.time.textContent = stamp(i === current ? Math.min(clock, LENGTH) : l.start);
      if (i !== current) return;
      for (const w of l.words) {
        const sung = Math.min(1, Math.max(0, (local - w.at) / (w.len * 0.9)));
        w.node.style.setProperty('--sung', sung.toFixed(3));
      }
    });
  };
  const frame = (now) => {
    if (sound) {
      clock = Math.max(0, sound.ctx.currentTime - sound.zero);
      // ostatni dźwięk wybrzmiewa, zanim demo wróci do cichej pętli
      if (clock > LENGTH + REST) {
        silence();
        clock = 0;
      }
    } else {
      if (!moving || !shown(box)) return;
      clock = (clock + Math.min(now - last, 100) / 1000) % (LENGTH + REST);
    }
    last = now;
    paint();
    raf = requestAnimationFrame(frame);
  };
  const run = () => {
    cancelAnimationFrame(raf);
    last = performance.now();
    raf = requestAnimationFrame(frame);
  };

  listen.hidden = false;
  listen.addEventListener('click', () => {
    if (sound) silence();
    else playFrom(0);
  });
  // klik w linijkę przewija jak w aplikacji, a dźwięk włącza tylko przycisk
  lines.forEach((l) =>
    l.li.querySelector('button').addEventListener('click', () => {
      clock = l.start;
      if (sound) playFrom(clock);
      else {
        if (!moving) clock += LINE - 0.01;
        paint();
      }
    })
  );
  // bez ruchu pierwsza linijka stoi zaśpiewana w całości, jak w HTML bez skryptu
  if (!moving) clock = LINE - 0.01;
  paint();
  onMotion.push(() => !sound && run());
  run();
  watch.observe(box);

  // słupki w miejscu numeru i paski pamięci grają raz, przy pierwszym pokazaniu
  const once = new IntersectionObserver(
    (entries) =>
      entries.forEach((e) => {
        if (!e.isIntersecting) return;
        e.target.classList.add('on');
        once.unobserve(e.target);
      }),
    { threshold: 0.6 }
  );
  document.querySelectorAll('.tracks li, .ram').forEach((n) => once.observe(n));
})();
