/* global zenithVideoId */
// Chrome ładuje tu service worker, Firefox ma video-id.js wcześniej na liście skryptów tła
globalThis.importScripts?.('video-id.js');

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
  // karta zostaje na swojej stronie, przeglądarka tylko pyta o otwarcie programu
  if (id && tab?.id !== undefined) chrome.tabs.update(tab.id, { url: `zenith://play?v=${id}` });
}

chrome.contextMenus?.onClicked.addListener(openLink);
