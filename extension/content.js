/* global zenithVideoId, zenithOpen */
// Cień DOM chroni przycisk przed stylami YouTube, a adres w linku widać po najechaniu
const host = document.createElement('div');
const root = host.attachShadow({ mode: 'open' });
const style = document.createElement('style');
style.textContent = `
  a { position: fixed; right: 24px; bottom: 88px; z-index: 2147483647; display: flex; align-items: center;
    gap: 8px; padding: 8px 14px; border: 1px solid #222938; border-radius: 999px; background: #0c0f19;
    color: #e6e9f0; font: 500 13px/1 system-ui, sans-serif; text-decoration: none;
    box-shadow: 0 6px 20px rgb(0 0 0 / 0.45); }
  a:hover { border-color: #4d8cff; }
  a:focus-visible { outline: 2px solid #4d8cff; outline-offset: 2px; }
  span { width: 0; height: 0; border-block: 5px solid transparent; border-left: 8px solid #4d8cff; }
`;
const link = document.createElement('a');
link.append(document.createElement('span'), chrome.i18n.getMessage('openIn'));
root.append(style, link);
link.title = chrome.i18n.getMessage('openHint');
link.addEventListener('click', (e) => {
  e.preventDefault();
  zenithOpen(shown);
});
// 88 px to miejsce nad paskiem odtwarzacza YouTube Music, a zwykły YouTube go nie ma
if (location.hostname === 'www.youtube.com') link.style.bottom = '24px';

// YouTube zmienia strony bez przeładowania, więc adres sprawdza się co sekundę
let shown = null;
function sync() {
  const id = zenithVideoId(location.href);
  if (id === shown) return;
  shown = id;
  if (id) {
    link.href = `zenith://play?v=${id}`;
    if (!host.isConnected) document.documentElement.append(host);
  } else host.remove();
}
sync();
setInterval(sync, 1000);
