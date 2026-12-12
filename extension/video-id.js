// zwykły skrypt, nie moduł: ładują go i skrypt treści, i tło w obu przeglądarkach
/* exported zenithVideoId */
function zenithVideoId(href) {
  let url;
  try {
    url = new URL(href);
  } catch {
    return null;
  }
  const host = url.hostname.replace(/^(www|m|music)\./, '');
  let id = null;
  if (host === 'youtu.be') id = url.pathname.slice(1);
  else if (host === 'youtube.com') {
    id = url.pathname === '/watch' ? url.searchParams.get('v') : null;
    id ??= url.pathname.match(/^\/(?:shorts|live)\/([^/]+)/)?.[1] ?? null;
  }
  return id && /^[\w-]{11}$/.test(id) ? id : null;
}
