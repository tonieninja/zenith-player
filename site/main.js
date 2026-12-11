// Strona działa bez JS; skrypt dobiera przycisk do systemu i odgrywa animacje, które pokazują aplikację w ruchu.
(() => {
  const pl = document.documentElement.lang === 'pl';
  document.documentElement.classList.add('js');
  // [etykieta przycisku, rodzaj pliku, system]; opis idzie jak w statycznym HTML: wersja, rodzaj, rozmiar, system
  const t = pl
    ? {
        'windows-x64': ['Pobierz na Windows', 'instalator x64', 'Windows 10 i 11'],
        'windows-arm': ['Pobierz na Windows ARM', 'instalator ARM64', 'Windows 11'],
        mac: ['Pobierz na macOS', 'uniwersalny .dmg', 'macOS 11 i nowsze'],
        linux: '.deb dla Debiana i Ubuntu, .rpm dla Fedory, AppImage dla reszty',
        gatekeeper:
          'Nie jest podpisany, więc otwórz go raz, potem Ustawienia systemowe, Prywatność i ochrona, Otwórz mimo to.',
        phone: 'Zenith działa na Windows, Linuksie i macOS. Otwórz tę stronę na komputerze.',
        copyLink: 'Kopiuj link',
        copied: 'Skopiowano',
        pause: 'Wstrzymaj animacje',
        play: 'Odtwórz animacje',
      }
    : {
        'windows-x64': ['Download for Windows', 'x64 installer', 'Windows 10 and 11'],
        'windows-arm': ['Download for Windows on ARM', 'ARM64 installer', 'Windows 11'],
        mac: ['Download for macOS', 'universal .dmg', 'macOS 11 or newer'],
        linux: '.deb for Debian and Ubuntu, .rpm for Fedora, AppImage for the rest',
        gatekeeper:
          'Not signed yet, so open it once, then System Settings, Privacy & Security, Open Anyway.',
        phone: 'Zenith is for Windows, Linux and macOS. Open this page on your computer.',
        copyLink: 'Copy link',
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

  async function detect() {
    const ua = navigator.userAgent;
    // iPadOS przedstawia się jako Macintosh, zdradza go dopiero ekran dotykowy
    if (/Android|iPhone|iPad/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1))
      return 'phone';
    if (/Mac OS X|Macintosh/.test(ua)) return 'mac';
    if (/Linux|X11|CrOS/.test(ua)) return 'linux';
    if (!/Windows/.test(ua)) return null;
    // tylko Chromium zdradza architekturę; Firefox na ARM udaje x64, więc domyślnie zostaje x64
    const h = await navigator.userAgentData
      ?.getHighEntropyValues(['architecture'])
      .catch(() => null);
    return h?.architecture === 'arm' ? 'windows-arm' : 'windows-x64';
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

  detect().then((os) => {
    if (!os) return;
    const spec = $('[data-get-spec]');
    const trust = $('[data-get-trust]');
    const here = (o) => row(o)?.classList.add('here');
    if (os === 'phone') {
      const copy = el('button', { type: 'button', className: 'btn alt', textContent: t.copyLink });
      get.replaceChildren(el('p', { className: 'phone', textContent: t.phone }), copy);
      copyButton(copy, () => location.href.split('#')[0]);
      spec.hidden = trust.hidden = true;
      return;
    }
    if (os === 'linux') {
      get.replaceChildren(
        button(link('linux-deb'), join('.deb', size('linux-deb'))),
        button(link('linux-rpm'), join('.rpm', size('linux-rpm')), 'btn alt'),
        button(link('linux-appimage'), join('AppImage', size('linux-appimage')), 'btn alt')
      );
      spec.textContent = join(`v${version}`, t.linux);
      trust.hidden = true;
      ['linux-deb', 'linux-rpm', 'linux-appimage'].forEach(here);
      return;
    }
    const a = link(os);
    if (!a) return;
    const [label, kind, sys] = t[os];
    get.replaceChildren(button(a, label));
    spec.textContent = join(`v${version}`, kind, size(os), sys);
    if (os === 'mac') trust.textContent = t.gatekeeper;
    here(os);
  });

  const cmd = $('.cmd code');
  if (cmd) copyButton($('.cmd .copy'), () => cmd.textContent.replace(/\s+/g, ' ').trim());

  // WCAG 2.2.2: film i linijki ruszają same, więc jeden przycisk je wstrzymuje; przy ograniczonym ruchu stoją
  let moving = !matchMedia('(prefers-reduced-motion: reduce)').matches;
  const onMotion = [];
  const video = $('.photo video');
  if (video) {
    const toggle = el('button', { type: 'button', className: 'copy motion' });
    const label = () => (toggle.textContent = moving ? t.pause : t.play);
    onMotion.push(label, () => (moving ? video.play().catch(() => {}) : video.pause()));
    toggle.addEventListener('click', () => {
      moving = !moving;
      onMotion.forEach((f) => f());
    });
    label();
    video.after(toggle);
    if (moving) video.play().catch(() => {});
    // iOS w trybie oszczędzania baterii blokuje autoplay, a play() przechodzi dopiero po pierwszym geście
    addEventListener('pointerdown', () => moving && video.play().catch(() => {}), { once: true });
  }

  const lines = [...document.querySelectorAll('.lyrics li')].map((li) => {
    const sung = li.querySelector('.sung');
    const text = sung.textContent;
    const words = text.split(' ').map((w) => el('span', { className: 'w', textContent: w }));
    sung.setAttribute('aria-label', text);
    words.forEach((w) => w.setAttribute('aria-hidden', 'true'));
    sung.replaceChildren(...words.flatMap((w, i) => (i ? [' ', w] : [w])));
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
  const frame = (now) => {
    if (!moving) return;
    clock = (clock + Math.min(now - last, 100) / 1000) % total;
    last = now;
    paint();
    raf = requestAnimationFrame(frame);
  };
  paint();
  const run = () => {
    cancelAnimationFrame(raf);
    last = performance.now();
    if (moving) raf = requestAnimationFrame(frame);
  };
  onMotion.push(run);
  run();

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
