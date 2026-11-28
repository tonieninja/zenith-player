// Strona działa bez JS; skrypt tylko dobiera przycisk do systemu i przewija linijki tekstu jak w aplikacji.
(() => {
  const pl = document.documentElement.lang === 'pl';
  const t = pl
    ? {
        win: 'Pobierz na Windows',
        arm: 'Pobierz na Windows ARM',
        mac: 'Pobierz na macOS',
        specWin: 'instalator x64 · Windows 10 i 11',
        specArm: 'instalator ARM64 · Windows 11',
        specMac: 'uniwersalny .dmg · macOS 11 i nowsze',
        specLinux: '.deb dla Debiana i Ubuntu, .rpm dla Fedory, AppImage dla reszty',
      }
    : {
        win: 'Download for Windows',
        arm: 'Download for Windows on ARM',
        mac: 'Download for macOS',
        specWin: 'x64 installer · Windows 10 and 11',
        specArm: 'ARM64 installer · Windows 11',
        specMac: 'universal .dmg · macOS 11 or newer',
        specLinux: '.deb for Debian and Ubuntu, .rpm for Fedora, AppImage for the rest',
      };

  const row = (os) => document.querySelector(`.files tr[data-os="${os}"]`);
  const link = (os) => row(os)?.querySelector('a[data-asset]');
  const size = (os) => row(os)?.querySelector('[data-size]')?.textContent.trim() || '';
  const version = document.querySelector('[data-version]')?.textContent.trim() || '';

  async function detect() {
    const ua = navigator.userAgent;
    if (/Android|iPhone|iPad/.test(ua)) return null;
    if (/Mac OS X|Macintosh/.test(ua)) return 'mac';
    if (/Linux|X11|CrOS/.test(ua)) return 'linux';
    if (!/Windows/.test(ua)) return null;
    // tylko Chromium zdradza architekturę; Firefox na ARM udaje x64, więc domyślnie zostaje x64
    try {
      const h = await navigator.userAgentData?.getHighEntropyValues(['architecture']);
      if (h?.architecture === 'arm') return 'windows-arm';
    } catch {}
    return 'windows-x64';
  }

  function button(a, label, alt) {
    const b = document.createElement('a');
    b.className = alt ? 'btn alt' : 'btn';
    b.href = a.href;
    b.innerHTML = document.querySelector('[data-get-main] svg').outerHTML;
    b.append(Object.assign(document.createElement('span'), { textContent: label }));
    return b;
  }

  detect().then((os) => {
    if (!os) return;
    const main = document.querySelector('[data-get-main]');
    const spec = document.querySelector('[data-get-spec]');
    const here = (o) => row(o)?.classList.add('here');
    if (os === 'linux') {
      main.replaceChildren(
        button(link('linux-deb'), `.deb · ${size('linux-deb')}`),
        button(
          link('linux-rpm'),
          `.rpm${size('linux-rpm') ? ' · ' + size('linux-rpm') : ''}`,
          true
        ),
        button(link('linux-appimage'), `AppImage · ${size('linux-appimage')}`, true)
      );
      spec.textContent = `v${version} · ${t.specLinux}`;
      ['linux-deb', 'linux-rpm', 'linux-appimage'].forEach(here);
      return;
    }
    const a = link(os);
    if (!a) return;
    const label = { 'windows-x64': t.win, 'windows-arm': t.arm, mac: t.mac }[os];
    const specText = { 'windows-x64': t.specWin, 'windows-arm': t.specArm, mac: t.specMac }[os];
    main.replaceChildren(button(a, label));
    spec.textContent = [`v${version}`, specText, size(os)].filter(Boolean).join(' · ');
    here(os);
  });

  // linijki idą po kolei jak w widoku tekstu; przy ograniczonym ruchu zostają statyczne
  const lines = [...document.querySelectorAll('.lyrics li')];
  if (!lines.length || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  let i = 0;
  const step = () => {
    const cur = lines[i];
    const ms = parseFloat(getComputedStyle(cur).getPropertyValue('--dur')) * 1000 || 3000;
    setTimeout(() => {
      cur.classList.replace('now', 'done');
      i += 1;
      if (i === lines.length) {
        setTimeout(() => {
          lines.forEach((l) => l.classList.remove('done', 'now'));
          i = 0;
          void lines[0].offsetWidth;
          lines[0].classList.add('now');
          step();
        }, 2200);
        return;
      }
      lines[i].classList.add('now');
      step();
    }, ms + 500);
  };
  step();
})();
