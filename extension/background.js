/* global zenithVideoId, zenithOpen */
globalThis.importScripts?.('video-id.js', 'open.js');

const MENU = 'open-in-zenith';

chrome.runtime.onInstalled.addListener(() => {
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
  chrome.scripting
    .executeScript({ target: { tabId: tab.id }, func: zenithOpen, args: [id] })
    .catch(() => chrome.tabs.update(tab.id, { url: `zenith://play?v=${id}` }));
}

chrome.contextMenus?.onClicked.addListener(openLink);

chrome.runtime.onMessage.addListener((message) => {
  if (message === 'missing')
    chrome.tabs.create({ url: 'https://github.com/tonieninja/zenith-player' });
});
