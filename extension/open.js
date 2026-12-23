/* exported zenithOpen */
// Braku Zenitha przeglądarka nie zgłasza, ale program albo pytanie o niego zabiera stronie fokus.
function zenithOpen(id) {
  const opened = () => {
    clearTimeout(timer);
    // po „zawsze zezwalaj” pytania nie ma, a program startuje dłużej niż 1,5 s, więc jeden sukces starcza na stałe
    chrome.storage.local.set({ opened: true });
  };
  const timer = setTimeout(async () => {
    removeEventListener('blur', opened);
    if (!(await chrome.storage.local.get('opened')).opened) chrome.runtime.sendMessage('missing');
  }, 1500);
  addEventListener('blur', opened, { once: true });
  location.href = `zenith://play?v=${id}`;
}
