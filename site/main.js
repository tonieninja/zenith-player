// Strona działa bez JS; skrypt dobiera przycisk do systemu i odgrywa animacje, które pokazują aplikację w ruchu.
(() => {
  const pl = document.documentElement.lang === 'pl';
  document.documentElement.classList.add('js');
  // [etykieta przycisku, rodzaj pliku, system]; opis idzie jak w statycznym HTML: wersja, rodzaj, rozmiar, system
  const t = pl
    ? {
        'windows-x64': ['Pobierz na Windows', 'instalator x64', 'Windows 10 i 11'],
        'windows-arm': ['Pobierz na Windows ARM', 'instalator ARM64', 'Windows 11'],
        'windows-x86': ['Pobierz na 32-bitowy Windows', 'instalator 32-bit', 'Windows 10'],
        mac: ['Pobierz na macOS', 'uniwersalny .dmg', 'macOS 11 i nowsze'],
        copied: 'Skopiowano',
        pause: 'Wstrzymaj animacje',
        play: 'Odtwórz animacje',
      }
    : {
        'windows-x64': ['Download for Windows', 'x64 installer', 'Windows 10 and 11'],
        'windows-arm': ['Download for Windows on ARM', 'ARM64 installer', 'Windows 11'],
        'windows-x86': ['Download for 32-bit Windows', '32-bit installer', 'Windows 10'],
        mac: ['Download for macOS', 'universal .dmg', 'macOS 11 or newer'],
        copied: 'Copied',
        pause: 'Pause animations',
        play: 'Play animations',
      };

  const $ = (s) => document.querySelector(s);
  const el = (tag, props) => Object.assign(document.createElement(tag), props);
  const row = (os) => $(`.files tr[data-os="${os}"]`);
  const link = (os) => row(os)?.querySelector('a[data-asset]');
  const size = (os) => row(os)?.querySelector('[data-size]')?.textContent.trim() || '';
  const join = (...parts) => parts.filter(Boolean).join(' · ');
  const version = $('[data-version]')?.textContent.trim() || '';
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
    const [label, kind, sys] = t[os];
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

  const lines = [...document.querySelectorAll('.lyrics li')].map((li) => {
    const sung = li.querySelector('.sung');
    const text = sung.textContent;
    const words = text.split(' ').map((w) => el('span', { className: 'w', textContent: w }));
    // aria-label na zwykłym span czytniki pomijają, więc całe zdanie idzie w ukrytym tekście
    const said = el('span', { className: 'sr', textContent: text });
    const drawn = el('span');
    drawn.setAttribute('aria-hidden', 'true');
    drawn.append(...words.flatMap((w, i) => (i ? [' ', w] : [w])));
    sung.replaceChildren(said, drawn);
    const time = li.querySelector('time');
    const [, m, sec] = time.textContent.match(/(\d+):([\d.]+)/);
    const dur = parseFloat(getComputedStyle(li).getPropertyValue('--dur')) || 3;
    // słowo rusza po części linijki proporcjonalnej do liter przed nim, bo dłuższe słowa śpiewa się dłużej
    let before = 0;
    const starts = words.map((w) => {
      const s = (before / text.length) * dur;
      before += w.textContent.length + 1;
      return s;
    });
    return { li, words, starts, time, base: +m * 60 + +sec, dur };
  });
  if (!lines.length) return;

  const GAP = 0.5;
  const total = lines.reduce((s, l) => s + l.dur + GAP, 0) + 2.2;
  const stamp = (s) =>
    `[${String(Math.floor(s / 60)).padStart(2, '0')}:${(s % 60).toFixed(2).padStart(5, '0')}]`;
  // bez ruchu pierwsza linijka stoi zaśpiewana w całości, jak w HTML bez skryptu
  let clock = moving ? 0 : lines[0].dur;
  let last = performance.now();
  let raf = 0;

  const paint = () => {
    let start = 0;
    for (const l of lines) {
      const local = clock - start;
      const active = local >= 0 && local < l.dur + GAP;
      l.li.classList.toggle('now', active);
      l.li.classList.toggle('done', local >= l.dur + GAP);
      l.words.forEach((w, i) => w.classList.toggle('on', local >= l.starts[i]));
      l.time.textContent = stamp(l.base + (active ? Math.min(local, l.dur) : 0));
      start += l.dur + GAP;
    }
  };
  // jeden zegar zamiast łańcucha timerów, więc linijki i licznik zawsze idą razem
  const box = lines[0].li.parentElement;
  const frame = (now) => {
    if (!moving || !shown(box)) return;
    clock = (clock + Math.min(now - last, 100) / 1000) % total;
    last = now;
    paint();
    raf = requestAnimationFrame(frame);
  };
  paint();
  const run = () => {
    cancelAnimationFrame(raf);
    last = performance.now();
    if (moving && shown(box)) raf = requestAnimationFrame(frame);
  };
  onMotion.push(run);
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
