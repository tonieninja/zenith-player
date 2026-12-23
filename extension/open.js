/* exported zenithOpen */
function zenithOpen(id) {
  const opened = () => {
    clearTimeout(timer);
    chrome.storage.local.set({ opened: true });
  };
  const timer = setTimeout(async () => {
    removeEventListener('blur', opened);
    if (!(await chrome.storage.local.get('opened')).opened) chrome.runtime.sendMessage('missing');
  }, 1500);
  addEventListener('blur', opened, { once: true });
  location.href = `zenith://play?v=${id}`;
}
