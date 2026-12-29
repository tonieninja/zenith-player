import { slonce, sloncePlaskie } from '/slonce.js';

const $ = (s, k = document) => k.querySelector(s),
  $$ = (s, k = document) => [...k.querySelectorAll(s)];
const dane = JSON.parse($('#dane').textContent),
  spokoj = matchMedia('(prefers-reduced-motion: reduce)').matches,
  strona = document.documentElement;
const mniej = (a, x, b) => Math.min(b, Math.max(a, x));
/** Ile z odcinka od a do b już minęło, 0–1, z miękkim startem i końcem. */
const etap = (a, b, x) => {
  const t = mniej(0, (x - a) / (b - a), 1);
  return t * t * t * (t * (6 * t - 15) + 10);
};

/* rozwinięte menu zamyka klawisz Esc, wybór i kliknięcie obok */
const zamknij = () =>
  $$('.gora details[open]').forEach((d) => {
    d.open = false;
  });
addEventListener('click', (e) => {
  if (e.target.closest('a') || !e.target.closest('.gora details')) zamknij();
});
addEventListener('keydown', (e) => {
  if (e.key === 'Escape') {
    $('.gora details[open] summary')?.focus();
    zamknij();
  }
});

/* plik dla tego komputera, a w telefonie link do wysłania na komputer */
const PLIK = {
  'windows-x64': 'x64-setup.exe',
  'windows-arm64': 'arm64-setup.exe',
  'windows-x86': 'x86-setup.exe',
  mac: 'universal.dmg',
};
export function system(ua, uad = {}, dotyk = 0) {
  if (/Android|iPhone|iPad|Mobile/i.test(ua) || (/Mac/.test(ua) && dotyk > 1)) return 'telefon';
  if (/Mac/.test(ua)) return 'mac';
  if (/Linux|X11|CrOS/.test(ua)) return 'linux';
  if (!/Windows/.test(ua)) return null;
  if (uad.architecture === 'arm' || /ARM64/.test(ua)) return 'windows-arm64';
  return uad.bitness === '32' && !uad.wow64 ? 'windows-x86' : 'windows-x64';
}
async function dobierzPlik() {
  const uad = await navigator.userAgentData
    ?.getHighEntropyValues?.(['architecture', 'bitness', 'wow64'])
    .catch(() => {});
  const co = system(navigator.userAgent, uad, navigator.maxTouchPoints);
  if (!co) return;
  const glowny = $('#glowny'),
    [napis, opis] = dane.systemy[co],
    plik = $(`[data-asset="${PLIK[co]}"]`);
  $('span', glowny).textContent = napis;
  $('#pod-glownym').prepend(opis + dane.kropka);
  if (plik) {
    glowny.href = plik.href;
    plik.closest('li').classList.add('twoj');
    plik.closest('details')?.setAttribute('open', '');
  }
  // system ostrzega przed niepodpisanym plikiem zaraz po pobraniu, więc rada zjawia się w tej chwili
  if (plik)
    glowny.addEventListener('click', () => {
      $('#pod-glownym').textContent = dane.poKliknieciu[co === 'mac' ? 1 : 0];
    });
  if (co === 'linux') glowny.href = '#linux';
  if (co === 'telefon') {
    $('.ikona', glowny).remove();
    glowny.addEventListener('click', async (e) => {
      e.preventDefault();
      const url = location.origin + location.pathname;
      if (navigator.share) return navigator.share({ url }).catch(() => {});
      await navigator.clipboard.writeText(url);
      $('span', glowny).textContent = dane.skopiowano;
    });
  }
}
dobierzPlik();
$$('.pliki a').forEach((a) =>
  a.addEventListener('click', () => {
    $('#ostrzezenie').open = true;
  })
);

/* melodia: gra ją strona, a filmy z okna i korona Słońca idą z nią w jednym czasie */
const okno = $('.okno'),
  guzik = $('.stery .przycisk'),
  suwaki = $$('.pasma input'),
  DLUGO = 40;
const PASMA = [25, 40, 63, 100, 160, 250, 400, 630, 1000, 1600, 2500, 4000, 6300, 10000, 16000];
const graNazwa = guzik.getAttribute('aria-label');
/** Film z okna programu: w otwarciu całe okno, przy tekście piosenki sam tekst z bliska. */
const nagraj = (gdzie) => {
  const film = document.createElement('video');
  Object.assign(film, { muted: true, playsInline: true, loop: true, preload: 'none' });
  film.disablePictureInPicture = true;
  film.setAttribute('aria-hidden', 'true');
  film.innerHTML = `<source src="/film/window.av1.mp4" type='video/mp4; codecs="av01.0.08M.08"'><source src="/film/window.mp4" type="video/mp4">`;
  film.onplaying = () => film.classList.add('gotowe');
  gdzie.append(film);
  return film;
};
const [film, zblizenie] = spokoj ? [] : [okno, $('.zblizenie')].map(nagraj);
const puszczaj = (f, widac) => {
  if (widac && f.paused) f.play().catch(() => {});
  else if (!widac && !f.paused) f.pause();
  if (widac && gra && f.readyState > 1 && Math.abs(f.currentTime - sekunda()) > 0.15)
    f.currentTime = sekunda();
};
let melodia,
  ctx,
  wejscie,
  filtry,
  widmo,
  zegar,
  gra = false;
let start = 0,
  nastepna = 0,
  miejsce = 0;
const probki = new Uint8Array(1024);
/** Sekunda melodii: z zegara dźwięku, a gdy nic nie gra, z filmu w oknie. */
const sekunda = () =>
  gra ? Math.max(0, ctx.currentTime - start) % DLUGO : film ? film.currentTime % DLUGO : 0;
const planuj = () => {
  while (start + nastepna * melodia.KROK < ctx.currentTime + 0.25) {
    const t = Math.max(start + nastepna * melodia.KROK, ctx.currentTime);
    melodia.krok(ctx, wejscie, nastepna % melodia.KROKOW, t);
    nastepna++;
  }
};
async function graj() {
  document.body.classList.add('gra');
  guzik.setAttribute('aria-label', guzik.dataset.pauza);
  if (!ctx) {
    ctx = new AudioContext(); // musi powstać w trakcie kliknięcia, przed pierwszym await
    melodia = await import('/melodia.js');
    filtry = suwaki.map(
      (s, i) =>
        new BiquadFilterNode(ctx, { type: 'peaking', frequency: PASMA[i], Q: 1.9, gain: +s.value })
    );
    widmo = new AnalyserNode(ctx, { fftSize: 2048, smoothingTimeConstant: 0.72 });
    const glosno = new GainNode(ctx, { gain: 1.5 }),
      sufit = new DynamicsCompressorNode(ctx, {
        threshold: -4,
        ratio: 20,
        attack: 0.002,
        release: 0.1,
      });
    [...filtry, glosno, sufit, widmo, ctx.destination].reduce((a, b) => (a.connect(b), b));
    miejsce = film?.currentTime ?? 0;
  }
  await ctx.resume();
  if (!document.body.classList.contains('gra')) return ctx.suspend();
  // stary tor milknie, bo ćwierć sekundy dźwięków jest już zaplanowane
  wejscie?.gain.setTargetAtTime(0, ctx.currentTime, 0.015);
  wejscie = melodia.tor(ctx, filtry[0]);
  start = ctx.currentTime + 0.06 - (miejsce % DLUGO);
  nastepna = Math.ceil((miejsce % DLUGO) / melodia.KROK);
  gra = true;
  clearInterval(zegar);
  zegar = setInterval(planuj, 60);
  planuj();
}
function stoj() {
  if (gra) miejsce = sekunda();
  gra = false;
  document.body.classList.remove('gra');
  clearInterval(zegar);
  ctx?.suspend();
  guzik.setAttribute('aria-label', graNazwa);
}
guzik.addEventListener('click', () =>
  document.body.classList.contains('gra') ? stoj() : graj().catch(stoj)
);
$('.stery').hidden = false;

/* pasma: ciepło, płasko, bas, głos, stare radio, w kolejności z tekstów */
const PRESETY = [
  [5, 6, 4, 2, 0, -2, -3, -1, 1, 3, 2, 0, 2, 4, 3],
  Array(15).fill(0),
  [9, 9, 8, 6, 4, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  [-6, -5, -4, -3, -2, 0, 2, 4, 5, 6, 5, 3, 0, -2, -4],
  [-12, -12, -12, -12, -9, -4, 1, 6, 9, 8, 2, -6, -12, -12, -12],
];
const zgas = () => $$('.preset').forEach((b) => b.setAttribute('aria-pressed', 'false'));
const pasmo = (i, db) => {
  suwaki[i].value = db;
  filtry?.[i].gain.setTargetAtTime(+db, ctx.currentTime, 0.02);
  rusz();
};
suwaki.forEach((s, i) => {
  s.disabled = false;
  s.addEventListener('input', () => {
    pasmo(i, s.value);
    zgas();
  });
});
// jeden ruch przez całą szerokość ustawia wszystkie pasma po drodze; palcem w pionie strona się przewija
const pasma = $('.pasma'),
  ciagnij = (e) => {
    const i = suwaki.findIndex((s) => {
      const r = s.parentElement.getBoundingClientRect();
      return e.clientX >= r.left && e.clientX < r.right;
    });
    if (i < 0) return;
    const r = suwaki[i].getBoundingClientRect();
    pasmo(i, mniej(-12, Math.round(12 - (24 * (e.clientY - r.top)) / r.height), 12));
    zgas();
  };
pasma.addEventListener('pointerdown', (e) => {
  if (e.pointerType !== 'touch') {
    e.preventDefault();
    ciagnij(e);
    e.target.focus?.({ preventScroll: true, focusVisible: false });
  }
  pasma.setPointerCapture(e.pointerId);
});
pasma.addEventListener(
  'pointermove',
  (e) => pasma.hasPointerCapture(e.pointerId) && e.buttons && ciagnij(e)
);
pasma.addEventListener('click', (e) => {
  if (e.pointerType === 'touch') {
    e.preventDefault();
    ciagnij(e);
  }
});
$$('.preset').forEach((b, n) =>
  b.addEventListener('click', () => {
    zgas();
    b.setAttribute('aria-pressed', 'true');
    PRESETY[n].forEach((db, i) => pasmo(i, db));
  })
);

/* barwy Słońca: od nieba po najjaśniejszy rozbłysk; style okna mają swoje */
const barwy = (...b) =>
  Float32Array.from(b.flatMap((x) => [0, 2, 4].map((i) => parseInt(x.slice(i, i + 2), 16) / 255)));
const OGIEN = barwy('03040d', '43090f', 'ee3d12', 'ffab3d', 'fff4d8');
const ZLOTO = barwy('050302', '4a1c02', 'd97706', 'ffc545', 'fff8e1');
const STYLE = {
  zenith: barwy('02040f', '0a1c5c', '2563f0', '8cc6ff', 'ffffff'),
  coral: barwy('0a0306', '4d0a1c', 'e8384f', 'ffa79a', 'fff1ec'),
  fjord: barwy('02070d', '0a2f4a', '2f8fc4', 'aee0fa', 'ffffff'),
  pixel: barwy('01080a', '053b3f', '0f9d8f', '97ecd8', 'f7fffb'),
  contrast: barwy('050507', '24262c', '7d818c', 'd5d8de', 'ffffff'),
  mono: barwy('010906', '043d1c', '1a9b4a', '9af0a6', 'f6fff2'),
  gazette: ZLOTO,
  brut: barwy('06030f', '281052', '7a4be0', 'd0b0ff', 'fffaff'),
  glass: barwy('03080a', '0a303a', '187074', 'ffe2b4', 'fffaf0'),
  hifi: barwy('080604', '35200c', 'c8751c', 'ffc778', 'fff4e0'),
  mochi: barwy('14070a', '5a2430', 'e08c9c', 'f8cdd4', 'fffaf0'),
  blueprint: barwy('020a1a', '0a2450', '1c56ab', 'cfe1ff', 'ffffff'),
};

/* ruch strony: otwarcie idzie za przewijaniem, a niebo dogania sekcję, która jest na ekranie */
const otwarcie = $('.otwarcie'),
  hero = $('.hero'),
  ramka = $('.ramka'),
  podpisOkna = $('.ile-zenith'),
  tekst = $('.tekst'),
  dzwiek = $('.dzwiek'),
  wyglad = $('.wyglad'),
  pobierz = $('.pobierz');
let W, H, rabek, duze, male;
const mierz = () => {
  W = innerWidth;
  // bez animacji scena mieści dwa ekrany pod sobą, a ramka zawsze zajmuje jeden
  H = $('.skala').clientHeight;
  // jasny brzeg tarczy kończy się nad nagłówkiem, ile by wierszy nie zajęły przyciski
  rabek = Math.min(0.42 * H, $('.przed').offsetTop - 0.075 * H);
  strona.style.setProperty('--rabek', `${rabek}px`);
  const k = parseFloat(getComputedStyle(ramka).top),
    pole = (W - 2 * k) * (H - 2 * k);
  // okno zajmuje 9/410 pola ramki, niezależnie od kształtu ekranu
  const w = Math.sqrt(((pole * MB[1]) / MB[0]) * (16 / 9)),
    d = Math.min(W * 0.88, (H * 0.86 * 16) / 9),
    [duzy, maly] = [d, w].map((x) => ({ x: (W - x) / 2, y: (H - (x * 9) / 16) / 2, w: x }));
  duze = duzy;
  male = maly;
  $('.skala').style.setProperty('--szer', `${w}px`);
  $('.skala').style.setProperty('--wys', `${(w * 9) / 16}px`);
  const szer = strona.classList.contains('ruch') ? d : w;
  Object.assign(okno.style, { width: `${szer}px`, height: `${(szer * 9) / 16}px` });
};
const MB = ['przegladarka', 'zenith'].map((b) => +$(`.ile-${b}`).dataset.mb);
if (!spokoj) {
  strona.classList.add('ruch');
  // link w ramce jest przezroczysty aż do końca otwarcia, a klawisz Tab może tam trafić wcześniej
  ramka.addEventListener('focusin', () => scrollTo(0, otwarcie.offsetHeight - H));
}

const plotno = document.createElement('canvas');
let rysuj = null,
  ostrosc = 1,
  wolne = 0;
const rozmiar = () => {
  // więcej niż 1600 punktów nie widać, bo zdjęcie ma 2048, a układ graficzny liczy je co klatkę
  const szer = Math.min(plotno.clientWidth * Math.min(devicePixelRatio, 1.5), 1700) * ostrosc,
    [w, h] = [szer, (szer * plotno.clientHeight) / plotno.clientWidth].map(Math.round);
  if (plotno.width === w && plotno.height === h) return;
  Object.assign(plotno, { width: w, height: h });
  rysowane = 0; // zmiana rozmiaru czyści płótno, więc ta sama klatka musi je narysować od nowa
};
const n = {
  x: 0,
  y: 0,
  r: 1,
  rozmycie: 0,
  jasnosc: 1,
  energia: 0,
  obrot: 2.2,
  barwy: OGIEN.slice(),
};
const korona = new Float32Array(15);
n.korona = korona;
n.pasma = [0, 1];
// kursor nad pierwszym ekranem podnosi koronę tam, gdzie jest
const kursor = { x: 0, sila: 0 };
if (!spokoj)
  hero.addEventListener('pointermove', (e) => {
    if (e.pointerType === 'mouse') Object.assign(kursor, { x: e.clientX, sila: 1 });
  });
let q = 0,
  przed = 0,
  dawneQ = 0,
  rysowane = 0,
  czas = 20;

const heroS = () => {
  const r = Math.max(0.62 * W, 0.55 * H);
  return { x: W / 2, y: rabek - r, r };
};
/** Dokąd zmierza niebo w sekcji, która właśnie jest na środku ekranu. */
const cel = () => {
  const srodek = H / 2,
    jest = (el) => {
      const r = el.getBoundingClientRect();
      return r.top < srodek && r.bottom > srodek && r;
    };
  if (pobierz.getBoundingClientRect().top < srodek) {
    const ziemia = $('.horyzont').getBoundingClientRect().top,
      p = Math.min(0.4 * W, 0.42 * H);
    return {
      x: W / 2,
      y: Math.max(ziemia + p * 0.12, p * 0.4),
      r: p,
      rozmycie: 0,
      jasnosc: 1,
      barwy: OGIEN,
    };
  }
  // tarcza gaśnie, zanim wjedzie na nią biały nagłówek spod korektora
  if (jest(dzwiek) && wyglad.getBoundingClientRect().top > H * 0.92) {
    const p = Math.max(1.05 * W, 0.8 * H),
      s = pasma.getBoundingClientRect();
    return {
      x: W / 2,
      y: s.bottom - s.height * 0.35 + p,
      r: p,
      rozmycie: 0,
      jasnosc: 1,
      barwy: ZLOTO,
    };
  }
  const dol = wyglad.getBoundingClientRect();
  if (dol.top < srodek)
    return {
      rozmycie: 1,
      jasnosc: 1,
      barwy: dol.bottom > srodek ? STYLE[$('[name="styl"]:checked').value] : STYLE.brut,
    };
  return { rozmycie: 1, jasnosc: 0.82, barwy: OGIEN };
};

/** Otwarcie: Słońce maleje do okładki w oknie, a okno maleje do 9 MB na ekranie o 410 MB. */
const otworz = () => {
  const start = heroS(),
    a = etap(0.04, 0.42, q),
    b = etap(0.2, 0.4, q),
    c = etap(0.5, 0.86, q),
    ln = Math.log;
  hero.style.opacity = 1 - etap(0.02, 0.16, q);
  hero.style.transform = `translateY(${-H * 0.16 * etap(0, 0.22, q)}px)`;
  hero.style.visibility = q > 0.17 ? 'hidden' : '';
  const skala = Math.exp(ln(male.w / duze.w) * c),
    ile = (1 - skala) / (1 - male.w / duze.w);
  okno.style.opacity = b;
  ramka.style.opacity = etap(0.6, 0.78, q);
  podpisOkna.style.opacity = etap(0.76, 0.9, q);
  // okładka na zrzucie okna: środek i promień tarczy w ułamkach szerokości
  const o = { x: duze.x + duze.w * 0.1843, y: duze.y + duze.w * 0.1994, r: duze.w * 0.1005 };
  const r = Math.exp(ln(start.r) + (ln(o.r) - ln(start.r)) * a),
    t = (start.r - r) / (start.r - o.r),
    x = start.x + (o.x - start.x) * t,
    y = start.y + (o.y - start.y) * t;
  // okno trzyma się Słońca okładką, więc jedno i drugie oddala się jednym ruchem
  const blisko = r / o.r,
    [dx, dy] = [x - (o.x - duze.x) * blisko, y - (o.y - duze.y) * blisko];
  okno.style.transform = `translate(${dx + (male.x - duze.x) * ile}px,${dy + (male.y - duze.y) * ile}px) scale(${blisko * skala})`;
  return {
    x,
    y,
    r,
    rozmycie: etap(0.44, 0.6, q),
    jasnosc: 1 - 0.3 * etap(0.44, 0.6, q),
    barwy: OGIEN,
  };
};

const klatka = (teraz) => {
  const dt = Math.min(0.1, (teraz - przed) / 1000 || 0.016);
  przed = teraz;
  const goni = (tempo) => 1 - Math.exp(-dt * tempo);
  if (!spokoj) czas += dt;

  const rO = otwarcie.getBoundingClientRect(),
    wOtwarciu = rO.bottom > H * 0.5;
  let c;
  if (!spokoj) {
    const dokad = mniej(0, -rO.top / (rO.height - H), 1);
    q += (dokad - q) * (Math.abs(dokad - q) > 0.5 ? 1 : goni(11));
    if (wOtwarciu || rO.bottom > 0) c = otworz();
    puszczaj(film, q > 0.16 && rO.bottom > 0);
    const rT = tekst.getBoundingClientRect();
    puszczaj(zblizenie, rT.top < H && rT.bottom > 0);
  } else if (wOtwarciu && rO.top > -H * 0.6)
    c = { ...heroS(), y: heroS().y + rO.top, rozmycie: 0, jasnosc: 1, barwy: OGIEN };

  if (rysuj) {
    const prosto = c && (wOtwarciu || spokoj);
    c = prosto ? c : cel();
    strona.classList.toggle('zloto', c.barwy === ZLOTO);
    if (c.r) {
      // tarcza, której i tak nie widać, zmienia miejsce od razu
      const g = prosto || n.rozmycie > 0.97 || spokoj ? 1 : goni(9);
      for (const k of ['x', 'y', 'r']) n[k] += (c[k] - n[k]) * g;
    }
    const g = spokoj ? 1 : prosto && q < 0.44 ? goni(14) : goni(3.2);
    n.rozmycie += (c.rozmycie - n.rozmycie) * (spokoj ? 1 : Math.max(g, goni(6)));
    if (Math.abs(c.rozmycie - n.rozmycie) < 0.004) n.rozmycie = c.rozmycie;
    n.jasnosc += (c.jasnosc - n.jasnosc) * g;
    for (let i = 0; i < 15; i++) n.barwy[i] += (c.barwy[i] - n.barwy[i]) * g;

    let suma = 0;
    if (gra) widmo.getByteFrequencyData(probki);
    const wDzwieku = c.barwy === ZLOTO && c.r > W;
    for (let i = 0; i < 15; i++) {
      const hz = Math.min(1023, Math.round((PASMA[i] / ctx?.sampleRate) * 2048)) || 1,
        sila = gra ? probki[Math.max(1, hz)] / 255 : 0;
      suma += sila;
      const db = suwaki[i].value / 12;
      const f = wDzwieku
        ? (db > 0 ? db * 0.75 : db * 0.65) + sila * 0.8
        : 0.75 *
          kursor.sila *
          Math.exp(-(((i / 14 - kursor.x / W) * 9) ** 2)) *
          (1 - etap(0, 0.1, q));
      korona[i] += (f - korona[i]) * (spokoj ? 1 : goni(wDzwieku ? 12 : 5));
    }
    n.energia += (suma / 15 - n.energia) * goni(9);
    kursor.sila *= Math.exp(-dt * 0.7);
    n.pasma = wDzwieku
      ? [suwaki[0], suwaki[14]].map((s) => {
          const r = s.parentElement.getBoundingClientRect();
          return r.left + r.width / 2;
        })
      : [0, W];
    // gdy karta graficzna nie nadąża, płótno maleje, a strona zostaje płynna
    if (!spokoj && document.visibilityState === 'visible') {
      wolne = dt > 0.024 ? wolne + 1 : Math.max(0, wolne - 0.5);
      if (wolne > 24 && ostrosc > 0.35) {
        ostrosc *= 0.72;
        wolne = 0;
        rozmiar();
      }
    }
    // samym plamom wystarcza 30 klatek, spokojnej tarczy 60, choćby ekran miał 200 Hz
    const jedzie = prosto && Math.abs(q - dawneQ) > 1e-5;
    dawneQ = q;
    if (spokoj || jedzie || teraz - rysowane > (n.rozmycie === 1 ? 31 : 14)) {
      rysowane = teraz;
      rysuj({ ...n, t: czas, obrot: 2.2 + (czas - 20) * 0.006 });
    }
  }
  if (!spokoj) requestAnimationFrame(klatka);
};
let czeka = false;
/** Bez animacji strona rysuje niebo tylko wtedy, gdy coś się zmieniło. */
function rusz() {
  if (!spokoj || czeka) return;
  czeka = true;
  requestAnimationFrame((t) => {
    czeka = false;
    klatka(t);
  });
}

mierz();
PRESETY[0].forEach((db, i) => pasmo(i, db));
{
  const s = heroS();
  Object.assign(n, s);
}
addEventListener('resize', () => {
  mierz();
  if (rysuj) rozmiar();
  rusz();
});
// pismo i obrazki dochodzą później i przesuwają sekcje
new ResizeObserver(() => {
  mierz();
  rusz();
}).observe(document.body);
if (spokoj) addEventListener('scroll', rusz, { passive: true });
// nagłówek wraca po otwarciu, a przy plikach do pobrania ustępuje miejsca
let poOtwarciu = false,
  przyPlikach = false;
const naglowek = () => $('.gora').classList.toggle('przyklejona', poOtwarciu && !przyPlikach);
new IntersectionObserver(([e]) => {
  poOtwarciu = !e.isIntersecting;
  naglowek();
}).observe(otwarcie);
new IntersectionObserver(([e]) => {
  przyPlikach = e.isIntersecting;
  naglowek();
}).observe($('#pobierz'));
requestAnimationFrame(klatka);

const obraz = new Image();
obraz.src = `/img/slonce-${Math.max(innerWidth, innerHeight) * devicePixelRatio > 1300 ? 2048 : 1024}.webp`;
obraz.decode().then(
  () => {
    $('.niebo').append(plotno);
    rozmiar();
    const bezWebGL = () => {
      plotno.remove();
      return sloncePlaskie($('.niebo'));
    };
    rysuj = slonce(plotno, obraz) ?? bezWebGL();
    if (!rysuj) return;
    plotno.addEventListener('webglcontextlost', () => {
      rysuj = bezWebGL();
    });
    rusz();
    requestAnimationFrame(() => strona.classList.add('zywe'));
  },
  () => {}
);

/* style okna: pozostałe wczytują się, gdy ktoś sięga do szafy, a stary zsuwa się z nowego */
const szafa = $('.wyglad'),
  lustro = $('.lustro');
const wczytaj = () =>
  $$('[name="styl"]').forEach((r) => {
    new Image().src = `/img/style/${r.value}-${$('[name="pora"]:checked').value}.webp`;
  });
szafa.addEventListener('pointerover', wczytaj, { once: true });
szafa.addEventListener('focusin', wczytaj, { once: true });
let tlo = getComputedStyle(lustro).backgroundImage;
szafa.addEventListener('change', async (e) => {
  if (e.target.name === 'pora') wczytaj();
  rusz();
  const stare = document.createElement('i');
  stare.style.backgroundImage = tlo;
  tlo = getComputedStyle(lustro).backgroundImage;
  if (spokoj) return;
  lustro.append(stare);
  const nowe = new Image();
  nowe.src = tlo.slice(5, -2);
  await nowe.decode().catch(() => {});
  await stare.animate(
    { clipPath: ['circle(120% at 50% 100%)', 'circle(0% at 50% 100%)'] },
    { duration: 800, easing: 'cubic-bezier(.65,0,.15,1)', fill: 'forwards' }
  ).finished;
  stare.remove();
});

/* style pokazują się same, dopóki ktoś nie sięgnie do listy */
const POKAZ = ['hifi', 'mochi', 'blueprint', 'zenith', 'glass'];
let reka = spokoj,
  ktory = 0;
for (const z of ['pointerover', 'focusin'])
  $('.szafa').addEventListener(z, () => (reka = true), { once: true });
const naEkranie = (el) => {
  const r = el.getBoundingClientRect();
  return !document.hidden && r.top < H / 2 && r.bottom > H / 2;
};
setInterval(() => {
  if (reka || !naEkranie(lustro)) return;
  const styl = $(`[name="styl"][value="${POKAZ[ktory++ % POKAZ.length]}"]`);
  styl.checked = true;
  styl.dispatchEvent(new Event('change', { bubbles: true }));
}, 6000);

/* układy okna zmieniają się w jednym kafelku */
const uklady = $$('.uklady img');
uklady[0].classList.add('widac');
if (!spokoj)
  setInterval(() => {
    if (!naEkranie(uklady[0].parentElement)) return;
    const i = uklady.findIndex((u) => u.classList.contains('widac'));
    uklady[i].classList.remove('widac');
    uklady[(i + 1) % uklady.length].classList.add('widac');
  }, 4000);
