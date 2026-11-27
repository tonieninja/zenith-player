(function () {
  try {
    var m = localStorage.getItem('zenith_appearance');
    if (m === 'light' || (m === 'system' && matchMedia('(prefers-color-scheme: light)').matches))
      document.documentElement.dataset.theme = 'light';
  } catch {
  }
})();
