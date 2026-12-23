/* spis funkcji: każde wpisane słowo musi być w nazwie, w opisie albo w ich angielskiej wersji */
const $ = (s) => document.querySelector(s),
  $$ = (s, k = document) => [...k.querySelectorAll(s)];
const prosto = (s) =>
  s
    .toLowerCase()
    .normalize('NFD')
    .replace(/[\p{M}.'’-]/gu, '')
    .replaceAll('ł', 'l')
    .replaceAll('ı', 'i');
const spis = $$('.grupy li').map((li) => [li, prosto(`${li.textContent} ${li.dataset.en ?? ''}`)]);
$('.szukacz').hidden = false;
$('#szukaj').addEventListener('input', (e) => {
  const slowa = prosto(e.target.value).split(/\s+/).filter(Boolean);
  let ile = 0;
  for (const [li, tresc] of spis) {
    li.hidden = !slowa.every((s) => tresc.includes(s));
    ile += !li.hidden;
  }
  for (const g of $$('.grupy section')) g.hidden = !$$('li:not([hidden])', g).length;
  $('.szukacz output').textContent = slowa.length ? `${ile} / ${spis.length}` : '';
  $('.brak').hidden = ile > 0;
});
