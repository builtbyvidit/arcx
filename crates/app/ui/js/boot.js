// Runs before the first paint so a saved theme does not flash.
(() => {
  let p = {};
  try { p = JSON.parse(localStorage.getItem('arcx.prefs') || '{}'); } catch {}
  const root = document.documentElement;
  const light = matchMedia('(prefers-color-scheme: light)').matches;
  root.dataset.theme = p.theme === 'light' || (p.theme === 'system' && light) ? 'light' : 'dark';
  const weak = (navigator.hardwareConcurrency || 4) <= 2
    || matchMedia('(prefers-reduced-transparency: reduce)').matches;
  root.dataset.effects = p.effects === 'reduced' || (p.effects !== 'full' && weak) ? 'reduced' : 'full';
})();
