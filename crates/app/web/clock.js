// Puts every clock in a page under ArcX's control, so that a frame is the same
// however long it took to draw.
(() => {
  let now = 0;
  const epoch = 1735689600000;
  const RealDate = Date;
  const later = window.setTimeout.bind(window);
  const paint = window.requestAnimationFrame.bind(window);
  const jobs = new Map();
  let frames = new Map();
  let last = 1;

  performance.now = () => now;
  window.Date = class extends RealDate {
    constructor(...given) { if (given.length) super(...given); else super(epoch + now); }
    static now() { return epoch + now; }
  };
  window.requestAnimationFrame = (f) => { frames.set(++last, f); return last; };
  window.cancelAnimationFrame = (id) => { frames.delete(id); };
  const add = (f, wait, again, args) => {
    jobs.set(++last, { f: typeof f === 'function' ? f : () => (0, eval)(f), at: now + Math.max(0, +wait || 0), every: again ? Math.max(4, +wait || 0) : 0, args });
    return last;
  };
  window.setTimeout = (f, wait, ...args) => add(f, wait, false, args);
  window.setInterval = (f, wait, ...args) => add(f, wait, true, args);
  window.clearTimeout = window.clearInterval = (id) => { jobs.delete(id); };

  // Loading code waits on timers too, so while the page loads they really run.
  const due = () => {
    for (let round = 0; round < 1000; round++) {
      const next = [...jobs].filter(([, j]) => j.at <= now).sort((a, b) => a[1].at - b[1].at || a[0] - b[0])[0];
      if (!next) return;
      const [id, job] = next;
      if (job.every) job.at += job.every; else jobs.delete(id);
      job.f(...job.args);
    }
  };
  const tick = () => { const list = frames; frames = new Map(); for (const f of list.values()) f(now); };
  const settle = () => new Promise((done) => later(done, 0));
  const drawn = () => new Promise((done) => paint(() => paint(done)));

  const begun = new WeakMap();
  const seekStyles = () => {
    for (const a of document.getAnimations()) {
      // One the author paused stays where it is.
      if (!begun.has(a)) { begun.set(a, a.playState === 'paused' ? null : now); a.pause(); }
      if (begun.get(a) !== null) a.currentTime = now - begun.get(a);
    }
  };
  // Held as soon as they start, or a short one would be over before the page is ready.
  for (const start of ['animationstart', 'transitionrun']) document.addEventListener(start, seekStyles, true);
  // Timelines registered by name are held by the page's author, ready to seek.
  const seekTimelines = () => {
    for (const t of Object.values(window.__timelines || {})) { if (t && t.pause) { t.pause(); (t.seek || t.time).call(t, now / 1000); } }
  };
  const seconds = (e, name) => { const v = parseFloat(e.getAttribute(name)); return Number.isFinite(v) ? v : null; };
  const seekClips = () => {
    for (const e of document.querySelectorAll('.clip[data-start]')) {
      const start = seconds(e, 'data-start'), length = seconds(e, 'data-duration');
      if (start === null) continue;
      e.style.visibility = now / 1000 >= start - 1e-6 && (length === null || now / 1000 < start + length - 1e-6) ? '' : 'hidden';
    }
  };
  const seekVideos = () => Promise.all([...document.querySelectorAll('video')].map((v) => {
    v.pause();
    const at = Math.max(0, now / 1000 - (seconds(v, 'data-start') || 0));
    const to = v.loop && v.duration ? at % v.duration : Math.min(at, Math.max(0, (v.duration || at) - 0.01));
    if (Math.abs(v.currentTime - to) < 0.001) return null;
    return new Promise((done) => { v.addEventListener('seeked', done, { once: true }); v.currentTime = to; later(done, 2000); });
  }));

  window.__arcx = {
    async ready() {
      while (document.readyState !== 'complete') await settle();
      await document.fonts.ready;
      await Promise.all([...document.images].map((i) => i.decode().catch(() => null)));
      await Promise.all([...document.querySelectorAll('video')].map((v) => v.readyState > 1 ? null : new Promise((done) => { v.addEventListener('loadeddata', done, { once: true }); v.addEventListener('error', done, { once: true }); later(done, 8000); })));
      for (let n = 0; n < 5; n++) { due(); await settle(); }
      seekStyles();
      return true;
    },
    length() {
      const root = document.querySelector('[data-composition-id][data-duration]');
      const ends = [...document.querySelectorAll('.clip[data-start][data-duration]')].map((e) => seconds(e, 'data-start') + seconds(e, 'data-duration'));
      const lines = Object.values(window.__timelines || {}).map((t) => t && t.duration ? t.duration() : 0);
      return root ? seconds(root, 'data-duration') : Math.max(0, ...ends, ...lines);
    },
    async seek(to) {
      // Small steps keep physics and chained timers honest across a jump.
      do {
        now = Math.min(to, now + 1000 / 30);
        due();
        tick();
        seekStyles();
        await settle();
      } while (now < to);
      seekTimelines();
      seekClips();
      if (window.arcx && window.arcx.seek) await window.arcx.seek(now / 1000);
      await seekVideos();
      await drawn();
    },
  };
})();
