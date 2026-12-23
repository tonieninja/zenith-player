/* global zenithVideoId, zenithOpen */
// Chrome ładuje tu service worker, Firefox ma oba pliki wcześniej na liście skryptów tła
globalThis.importScripts?.('video-id.js', 'open.js');

const MENU = 'open-in-zenith';

chrome.runtime.onInstalled.addListener(() => {
  // Firefox na Androidzie nie ma menu kontekstowego
  chrome.contextMenus?.create({
    id: MENU,
    title: chrome.i18n.getMessage('openIn'),
    contexts: ['link'],
    targetUrlPatterns: ['*://*.youtube.com/watch*', '*://*.youtube.com/shorts/*', '*://youtu.be/*'],
  });
});

function openLink(info, tab) {
  const id = info.menuItemId === MENU && zenithVideoId(info.linkUrl);
  if (!id || tab?.id === undefined) return;
  // przeglądarka wysyła samą treść zenithOpen, więc ta funkcja nie może używać niczego spoza siebie
  chrome.scripting
    .executeScript({ target: { tabId: tab.id }, func: zenithOpen, args: [id] })
    // strony przeglądarki i sklepu z dodatkami nie wpuszczają skryptów
    .catch(() => chrome.tabs.update(tab.id, { url: `zenith://play?v=${id}` }));
}

chrome.contextMenus?.onClicked.addListener(openLink);

chrome.runtime.onMessage.addListener((message) => {
  if (message === 'missing')
    chrome.tabs.create({ url: 'https://github.com/tonieninja/zenith-player' });
});
