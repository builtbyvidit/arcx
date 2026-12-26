import * as act from './actions.js';
import { draw } from './art.js';
import { menu } from './float.js';
import { slider } from './fields.js';
import { end, find } from './ops.js';
import { seek } from './player.js';
import { S, edit, emit, fps, gesture, on, only, prefs, select, selected, setPref, snapFrame } from './store.js';
import { KIND_ICON, clamp, clock, fill, h, icon, iconButton, perFrame, plural, round, timecode, track } from './util.js';
import { keysOf } from './commands.js';

const HEAD = 176, RULER = 26, TAIL = 240, SNAP = 8, GRIP = 7, LANE = 22;
const ROWS = { compact: [40, 32, 24], normal: [58, 42, 28], tall: [84, 62, 34] };  // video, pictures and sound, one line

let pps = 40, viewW = 800, viewH = 200, sx = 0, sy = 0;
let rows = [];             // top to bottom: {track, ti, y, h}
let D = null;              // the drag in progress
let ink = {};
const els = new Map();     // clip id -> element and what it last showed
let el, scroller, inner, ruler, rowsEl, layer, playhead, guide, guideLabel, insertLine, marquee, mini, lane, empty, zoomer, status;

export function createTimeline() {
  const cv = h('canvas', { class: 'tl-ticks', 'aria-hidden': 'true' });
  ruler = h('div', { class: 'tl-ruler' },
    h('div', { class: 'tl-corner' }, h('span', null, 'Tracks'), iconButton('plus', 'Add to the timeline', (e) => addMenu(e.currentTarget), { size: 16 })), cv);
  ruler.cv = cv;
  rowsEl = h('div', { class: 'tl-rows' });
  layer = h('div', { class: 'tl-clips', role: 'group', 'aria-label': 'Clips' });
  lane = h('div', { class: 'tl-lane' });
  playhead = h('div', { class: 'tl-play', 'aria-hidden': 'true' }, h('i'));
  guideLabel = h('span');
  guide = h('div', { class: 'tl-guide', hidden: true }, guideLabel);
  insertLine = h('div', { class: 'tl-insert', hidden: true });
  marquee = h('div', { class: 'tl-marquee', hidden: true });
  empty = h('div', { class: 'tl-empty' }, h('p', null, 'Drop video, pictures or sound here'), h('small', null, 'or press Ctrl+I to choose files'));
  inner = h('div', { class: 'tl-inner' }, ruler, rowsEl, layer, lane, guide, insertLine, marquee, playhead);
  scroller = h('div', { class: 'tl-scroll', tabindex: -1 }, inner);
  mini = h('canvas', { class: 'tl-mini', 'aria-hidden': 'true', hidden: true });
  el = h('section', { class: 'tl', 'aria-label': 'Timeline' }, toolbar(), h('div', { class: 'tl-body' }, scroller, empty), mini);

  scroller.addEventListener('scroll', () => { sx = scroller.scrollLeft; sy = scroller.scrollTop; paint(); }, { passive: true });
  scroller.addEventListener('wheel', wheel, { passive: false });
  scroller.addEventListener('pointerdown', press);
  scroller.addEventListener('pointermove', hover);
  // The drag captured the pointer, so ask what is really under it.
  scroller.addEventListener('dblclick', (e) => { if (document.elementFromPoint(e.clientX, e.clientY)?.closest('.clip')) emit('inspect'); });
  scroller.addEventListener('contextmenu', context);
  mini.addEventListener('pointerdown', pan);
  new ResizeObserver(() => {
    const first = !viewW || viewW === 800;
    viewW = scroller.clientWidth; viewH = scroller.clientHeight;
    if (first && S.project) fit(); else paint();
  }).observe(scroller);

  let framed = false;
  on('project', () => { if (!framed && scroller.clientWidth) { framed = true; viewW = scroller.clientWidth; fit(); } layoutRows(); paint(); });
  on('selection', () => { drawLane(); paint(); });
  on('time', (how) => { movePlayhead(how); if (!S.playing) laneValues(); });
  on('play', () => { drawLane(); });
  on('marks media', () => paint(true));
  on('art', (src) => { for (const [, c] of els) if (c.clip.src === src) c.stale = true; paint(); });
  on('prefs', (k) => { if (k === 'rows' || k === 'keyLane') { layoutRows(); drawLane(); paint(true); } if (k === 'theme') readInk(); });
  addEventListener('arcx-theme', () => { readInk(); paint(true); });
  readInk();
  return el;
}

function readInk() {
  const c = getComputedStyle(document.documentElement);
  const v = (n) => c.getPropertyValue(n).trim();
  ink = { wave: v('--clip-wave'), word: v('--clip-word'), on: v('--clip-text'), line: v('--clip-line'), mark: v('--clip-mark'), tick: v('--line-2'), label: v('--text-3'), view: v('--line-2') };
  for (const k in KIND_ICON) ink[k] = v('--k-' + k);
}

/* ---- Toolbar ------------------------------------------------------------------ */
function toolbar() {
  const now = h('input', { class: 'tc', 'aria-label': 'Playhead time', 'data-tip': 'Type a time to jump there', spellcheck: 'false', autocomplete: 'off' });
  const total = h('span', { class: 'tc-total' });
  const show = () => { if (document.activeElement !== now) now.value = timecode(S.time, fps()); };
  on('time project', show);
  on('project', () => { total.textContent = timecode(S.length, fps()); });
  now.addEventListener('focus', () => now.select());
  now.addEventListener('keydown', (e) => {
    e.stopPropagation();
    if (e.key === 'Enter') { emit('goto', now.value); now.blur(); }
    if (e.key === 'Escape') now.blur();
  });
  now.addEventListener('blur', () => { now.value = timecode(S.time, fps()); });

  const b = (ic, tip, id, run) => iconButton(ic, tip, run, { keys: keysOf(id) });
  const cut = b('split', 'Split at the playhead', 'split', act.split);
  const q = b('trimStart', 'Trim start to playhead', 'trimStart', () => act.trimTo('start'));
  const w = b('trimEnd', 'Trim end to playhead', 'trimEnd', () => act.trimTo('end'));
  const dup = b('duplicate', 'Duplicate', 'duplicate', act.duplicate);
  const del = b('trash', 'Delete', 'delete', () => act.remove());
  const snap = iconButton('snap', 'Snapping', () => setPref('snap', !prefs.snap), { pressed: prefs.snap, keys: keysOf('snap') });
  const ripple = iconButton('ripple', 'Ripple: later clips follow an edit', () => setPref('ripple', !prefs.ripple), { pressed: prefs.ripple, keys: keysOf('ripple') });
  const keys = iconButton('key', 'Keyframes of the selected clip', () => setPref('keyLane', !prefs.keyLane), { pressed: prefs.keyLane });
  on('prefs', () => { snap.setAttribute('aria-pressed', prefs.snap); ripple.setAttribute('aria-pressed', prefs.ripple); keys.setAttribute('aria-pressed', prefs.keyLane); });
  on('selection project', () => { dup.disabled = !S.selection.size; del.disabled = !S.selection.size; });

  status = h('span', { class: 'tl-status', 'aria-live': 'polite' });
  on('selection', () => { status.textContent = S.selection.size > 1 ? `${plural(S.selection.size, 'clip')} selected` : ''; });
  zoomer = slider({ label: 'Timeline zoom', min: 0, max: 1, value: 0.5, oninput: (v) => zoomTo(fromSlider(v)) });
  return h('div', { class: 'tl-bar', role: 'toolbar', 'aria-label': 'Timeline tools' },
    h('div', { class: 'tc-box' }, now, total),
    h('div', { class: 'grp' }, cut, q, w), h('div', { class: 'grp' }, dup, del), h('div', { class: 'grp' }, snap, ripple, keys),
    status, h('div', { class: 'gap' }),
    h('div', { class: 'grp' }, iconButton('zoomOut', 'Zoom out', () => zoomBy(1 / 1.5), { keys: keysOf('zoomOut') }), zoomer, iconButton('zoomIn', 'Zoom in', () => zoomBy(1.5), { keys: keysOf('zoomIn') }),
      iconButton('fit', 'Show the whole project', fit, { keys: keysOf('fit') })));
}

/* ---- Zoom and position ------------------------------------------------------------ */
const laneW = () => Math.max(100, viewW - HEAD);
const fitPps = () => laneW() * 0.94 / Math.max(1, S.length);
const minPps = () => Math.min(fitPps() * 0.6, 20);
const maxPps = () => fps() * 14;
const fromSlider = (v) => minPps() * (maxPps() / minPps()) ** v;
const toSlider = (p) => Math.log(p / minPps()) / Math.log(maxPps() / minPps());

/** Zooms while keeping the time under `x` (px from the lane's left edge) in place. */
function zoomTo(next, x) {
  next = clamp(next, minPps(), maxPps());
  if (x == null) { const p = S.time * pps - sx; x = p > 0 && p < laneW() ? p : laneW() / 2; }
  const t = (sx + x) / pps;
  pps = next;
  sizeInner();
  scroller.scrollLeft = sx = Math.max(0, t * pps - x);
  zoomer.set(toSlider(pps));
  drawLane();
  paint(true);
}
export const zoomBy = (k) => zoomTo(pps * k);
export function fit() { pps = fitPps(); sizeInner(); scroller.scrollLeft = sx = 0; zoomer.set(toSlider(pps)); drawLane(); paint(true); }

function sizeInner() { inner.style.width = HEAD + Math.max(laneW(), S.length * pps + TAIL) + 'px'; }

function wheel(e) {
  if (e.ctrlKey || e.metaKey) {
    e.preventDefault();
    const x = e.clientX - scroller.getBoundingClientRect().left - HEAD;
    zoomTo(pps * Math.exp(-clamp(e.deltaY, -120, 120) * 0.0032), Math.max(0, x));
  } else if (!e.shiftKey && !e.deltaX && scroller.scrollHeight <= scroller.clientHeight + 1) {
    e.preventDefault();
    scroller.scrollLeft += e.deltaY;
  }
}

function movePlayhead(how) {
  const x = S.time * pps;
  playhead.style.transform = `translateX(${HEAD + x}px)`;
  playhead.classList.toggle('off', x < sx - 0.5);
  if (how === 'play' && prefs.follow && (x > sx + laneW() - 24 || x < sx)) scroller.scrollLeft = Math.max(0, x - 60);
  else if (how === 'show' && (x > sx + laneW() - 24 || x < sx)) scroller.scrollLeft = Math.max(0, x - laneW() / 2);
}
export const reveal = (clip) => {
  const x = clip.start * pps, r = rows.find((q) => q.track.clips.some((c) => c.id === clip.id));
  if (x < sx || x > sx + laneW() - 40) scroller.scrollLeft = Math.max(0, x - 60);
  if (r && (r.y < sy || r.y + r.h > sy + viewH - RULER)) scroller.scrollTop = Math.max(0, r.y - 20);
};

/* ---- Rows ---------------------------------------------------------------------------- */
function rowHeight(t) {
  const [media, sound, line] = ROWS[prefs.rows] || ROWS.normal;
  if (!t.clips.length) return ROWS.normal[2];
  if (t.clips.some((c) => c.type === 'video')) return media;
  return t.clips.some((c) => c.type === 'audio' || c.type === 'image') ? sound : line;
}

let rowSig = '';
function layoutRows() {
  const list = S.project.tracks;
  let y = 0;
  rows = [];
  for (let i = list.length - 1; i >= 0; i--) { const hh = rowHeight(list[i]); rows.push({ track: list[i], ti: i, y, h: hh }); y += hh; }
  empty.hidden = list.some((t) => t.clips.length) || list.length > 0;
  sizeInner();
  const sig = rows.map((r) => [r.track.id, r.h, act.trackName(r.track), r.track.muted, r.track.hidden, r.track.locked, act.isAudioTrack(r.track)]).join('|');
  if (sig !== rowSig) {
    rowSig = sig;
    fill(rowsEl, rows.map(rowHead));
    layer.style.height = y + 'px';
  }
  drawLane();
}

function rowHead(r) {
  const t = r.track, audio = act.isAudioTrack(t), video = t.clips.some((c) => c.type === 'video');
  const flag = (k, onIcon, offIcon, tipOn, tipOff) => iconButton(t[k] ? onIcon : offIcon, t[k] ? tipOn : tipOff, () => act.toggleTrack(S.project.tracks[r.ti], k), { size: 16, pressed: !!t[k], class: t[k] ? 'lit' : 'quiet' });
  const name = h('span', { class: 'th-name', ondblclick: () => rename(r, name) }, act.trackName(t));
  const head = h('div', { class: 'th', onpointerdown: (e) => { if (!e.target.closest('button,input') && e.button === 0) reorder(e, r); } },
    h('span', { class: 'th-kind', style: { background: `var(--k-${kindOf(t)})` } }), name,
    (audio || video) && flag('muted', 'mute', 'sound', 'Unmute track', 'Mute track'),
    !audio && flag('hidden', 'eyeOff', 'eye', 'Show track', 'Hide track'),
    flag('locked', 'lock', 'unlock', 'Unlock track', 'Lock track'));
  return h('div', { class: 'tr' + (t.hidden || (t.muted && audio) ? ' dim' : '') + (t.locked ? ' locked' : ''), style: { height: r.h + 'px' }, data: { ti: r.ti } }, head);
}
const kindOf = (t) => (t.clips.find((c) => c.type === 'video') || t.clips[0])?.type || 'none';

export function rename(r, name) {
  const input = h('input', { class: 'th-edit', value: r.track.name || act.trackName(r.track), 'aria-label': 'Track name' });
  let done = false;
  const finish = (save) => { if (done) return; done = true; const v = input.value.trim(); input.replaceWith(name); if (save && v !== act.trackName(r.track)) act.setTrack(r.track, { name: v || null }, 'Rename track'); };
  input.addEventListener('blur', () => finish(true));
  input.addEventListener('keydown', (e) => { e.stopPropagation(); if (e.key === 'Enter') finish(true); if (e.key === 'Escape') finish(false); });
  name.replaceWith(input);
  input.focus(); input.select();
}

function reorder(e, r) {
  let to = null;
  const box = scroller.getBoundingClientRect(), head = e.currentTarget;
  track(e, {
    on: e.target,
    move: (ev) => {
      if (to == null && Math.abs(ev.clientY - e.clientY) < 5) return;
      head.classList.add('lifted');
      const y = ev.clientY - box.top + sy - RULER;
      const i = rows.findIndex((q) => y < q.y + q.h / 2);
      const gap = i < 0 ? rows.length : i;           // the gap above display row `gap`
      insertLine.hidden = false;
      insertLine.style.transform = `translate(${sx}px, ${RULER + (rows[gap]?.y ?? rows.at(-1).y + rows.at(-1).h) - 1}px)`;
      const above = rows.length - gap;                // tracks below that gap
      to = above > r.ti ? above - 1 : above;
    },
    up: () => { insertLine.hidden = true; head.classList.remove('lifted'); if (to != null) act.moveTrack(S.project.tracks[r.ti], to); },
    cancel: () => { insertLine.hidden = true; head.classList.remove('lifted'); },
  });
}

/* ---- Drawing ------------------------------------------------------------------------------ */
let force = false;
const paintSoon = perFrame(render);
function paint(all) { if (all === true) force = true; paintSoon(); }

function render() {
  if (!S.project) return;
  const dpr = Math.min(2, devicePixelRatio || 1);
  drawRuler(dpr);
  movePlayhead();
  const left = sx - 200, right = sx + laneW() + 200;
  const seen = new Set();
  const top = sy - 60, bottom = sy + viewH;
  const focusId = S.selection.values().next().value;
  let art = 0, more = false;
  S.project.tracks.forEach((t, ti) => {
    for (const clip of t.clips) {
      const at = D?.over?.get(clip.id);
      const start = at ? at.start : clip.start;
      const x = start * pps, w = Math.max(3, clip.duration * pps);
      if (x > right || x + w < left) continue;
      const row = rows[rows.length - 1 - (at ? at.ti : ti)];
      if (!row || (!at && (row.y > bottom || row.y + row.h < top))) continue;
      seen.add(clip.id);
      let c = els.get(clip.id);
      if (!c) els.set(clip.id, c = makeClip(clip));
      const hh = (at?.h ?? row.h) - 3, y = at?.y ?? row.y + 1;
      const pos = `translate(${x}px, ${y}px)`;
      if (c.pos !== pos) c.el.style.transform = c.pos = pos;
      if (c.w !== w || c.h !== hh) { c.el.style.width = Math.max(3, w - 1) + 'px'; c.el.style.height = hh + 'px'; c.w = w; c.h = hh; c.stale = true; }
      const cls = 'clip' + (S.selection.has(clip.id) ? ' sel' : '') + (at ? ' moving' : '') + (S.marks.has(clip.id) ? ' marked' : '') + (clip.hidden || t.hidden ? ' off' : '') + (t.locked ? ' locked' : '') + (w < 34 ? ' tiny' : '');
      if (c.cls !== cls) { c.el.className = c.cls = cls; c.el.setAttribute('aria-pressed', String(S.selection.has(clip.id))); }
      c.el.tabIndex = clip.id === focusId || (!focusId && seen.size === 1) ? 0 : -1;
      if (c.clip !== clip) { dress(c, clip); c.stale = true; }
      const lx = Math.max(0, Math.min(sx - x, w - 60));
      if (c.lx !== lx) c.label.style.transform = `translateX(${c.lx = lx}px)`;
      // Redraw when something changed or the window has scrolled past what was drawn.
      const from = Math.max(0, Math.floor(left - x)), to = Math.min(w - 1, Math.ceil(right - x));
      const needFrom = Math.max(0, sx - x), needTo = Math.min(w - 1, sx + laneW() - x);
      if (c.stale || force || c.pps !== pps || needFrom < c.from - 0.5 || needTo > c.to + 0.5) {
        if (art++ < 14 || c.pps !== pps) { drawClip(c, clip, { w: w - 1, hgt: hh, from, to, dpr }); c.stale = false; } else { c.stale = true; more = true; }
      }
    }
  });
  force = false;
  for (const [id, c] of els) if (!seen.has(id)) { if (c.el.contains(document.activeElement)) scroller.focus({ preventScroll: true }); c.el.remove(); els.delete(id); }
  drawMini(dpr);
  if (more) paint();
}

function makeClip(clip) {
  const cv = h('canvas', { 'aria-hidden': 'true' }), label = h('span', { class: 'clip-label' });
  const node = h('div', { class: 'clip', role: 'button', data: { id: clip.id } }, cv, label, h('i', { class: 'edge l' }), h('i', { class: 'edge r' }), h('i', { class: 'pencil' }));
  layer.append(node);
  return { el: node, cv, label, stale: true, clip: null, from: 0, to: -1 };
}

function dress(c, clip) {
  if (!c.clip || c.clip.type !== clip.type) c.el.dataset.kind = clip.type;
  c.clip = clip;
  const name = act.clipName(clip);
  const showName = clip.type !== 'captions';
  fill(c.label, showName && icon(KIND_ICON[clip.type], 14), showName && h('span', { class: 'one' }, name), clip.speed && clip.speed !== 1 && h('b', null, round(clip.speed, 2) + 'x'));
  c.el.setAttribute('aria-label', `${name}, ${clip.type}, ${timecode(clip.start, fps())} to ${timecode(end(clip), fps())}`);
}

function drawClip(c, clip, { w, hgt, from, to, dpr }) {
  const wide = Math.max(1, to - from);
  c.cv.width = Math.ceil(wide * dpr); c.cv.height = Math.ceil(hgt * dpr);
  c.cv.style.width = wide + 'px'; c.cv.style.height = hgt + 'px';
  c.cv.style.transform = `translateX(${from}px)`;
  const g = c.cv.getContext('2d');
  g.setTransform(dpr, 0, 0, dpr, -from * dpr, 0);
  draw(g, clip, { w, hgt, from, to, pps, ink });
  c.from = from; c.to = to; c.pps = pps;
}

const STEPS = [0.1, 0.2, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800, 3600];
function drawRuler(dpr) {
  const cv = ruler.cv, w = laneW(), g = cv.getContext('2d');
  if (cv.width !== Math.round(w * dpr) || cv.height !== RULER * dpr) { cv.width = Math.round(w * dpr); cv.height = RULER * dpr; cv.style.width = w + 'px'; }
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.clearRect(0, 0, w, RULER);
  const f = fps(), frames = [1, 2, 5, 10].map((n) => n / f);
  const all = pps > f * 5 ? [...frames, ...STEPS.filter((s) => s >= 0.5)] : STEPS.filter((s) => s >= 1);
  const major = all.find((s) => s * pps >= 74) || 3600;
  const parts = major < 0.5 ? Math.round(major * f) : major === 1 ? 4 : major === 15 || major === 30 ? 3 : major === 2 ? 4 : 5;
  const minor = major / parts;
  g.font = '11px "Segoe UI Variable Small", "Segoe UI", sans-serif';
  g.textBaseline = 'middle';
  const first = Math.floor(sx / pps / minor);
  // Past the end of the project the ruler fades, so its length is plain to see.
  for (let i = first; ; i++) {
    const t = i * minor, x = Math.round(t * pps - sx) + 0.5;
    if (x > w) break;
    const big = i % parts === 0;
    g.globalAlpha = t > S.length + 1e-6 ? 0.45 : 1;
    g.fillStyle = ink.tick;
    g.fillRect(x - 0.5, big ? RULER - 9 : RULER - 5, 1, big ? 9 : 5);
    if (big) { g.fillStyle = ink.label; g.fillText(major < 1 ? timecode(t, f) : clock(t), x + 4, 11); }
  }
  g.globalAlpha = 1;
}

function drawMini(dpr) {
  const span = Math.max(S.length, 1), whole = span * pps > laneW() * 1.15;
  if (mini.hidden === whole) mini.hidden = !whole;
  if (!whole) return;
  const w = viewW - HEAD - 16, hh = 22;
  if (mini.width !== Math.round(w * dpr)) { mini.width = Math.round(w * dpr); mini.height = hh * dpr; mini.style.width = w + 'px'; }
  const g = mini.getContext('2d'), k = w / span;
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.clearRect(0, 0, w, hh);
  const rh = Math.min(3, (hh - 6) / rows.length);
  for (const r of rows) for (const c of r.track.clips) {
    g.fillStyle = ink[c.type];
    g.fillRect(c.start * k, 4 + rows.indexOf(r) * rh, Math.max(1, c.duration * k - 0.5), Math.max(1, rh - 0.5));
  }
  g.fillStyle = ink.label;
  g.fillRect(S.time * k, 0, 1, hh);
  g.strokeStyle = ink.mark; g.lineWidth = 1;
  g.strokeRect(sx / pps * k + 0.5, 1.5, Math.max(8, laneW() / pps * k), hh - 3);
}

function pan(e) {
  const r = mini.getBoundingClientRect();
  const to = (ev) => { scroller.scrollLeft = ((ev.clientX - r.left) / r.width) * S.length * pps - laneW() / 2; };
  to(e);
  track(e, { move: to });
}

/* ---- Pointer work ---------------------------------------------------------------------------- */
let box;
const timeAt = (x) => Math.max(0, (x - box.left - HEAD + scroller.scrollLeft) / pps);
const yAt = (y) => y - box.top - RULER + scroller.scrollTop;
const rowAt = (y) => rows.find((r) => y >= r.y && y < r.y + r.h);

function hover(e) {
  const c = e.buttons ? null : e.target.closest?.('.clip');
  if (!c) return;
  const r = c.getBoundingClientRect(), g = Math.min(GRIP, r.width / 4);
  c.classList.toggle('grip', e.clientX < r.left + g || e.clientX > r.right - g);
}

function press(e) {
  box = scroller.getBoundingClientRect();
  if (e.button === 1) return grab(e);
  if (e.button || e.target.closest('button,input')) return;
  if (e.target.closest('.tl-lane')) return pressLane(e);
  if (e.target.closest('.tl-ruler') && !e.target.closest('.tl-corner')) return scrub(e);
  const c = e.target.closest('.clip');
  if (e.clientX - box.left < HEAD) return;
  if (!c) return sweep(e);
  const id = c.dataset.id, f = find(S.project, id);
  if (!f) return;
  c.focus({ preventScroll: true });
  const multi = e.shiftKey || e.ctrlKey || e.metaKey;
  if (multi) return select(id, { toggle: true });
  const was = S.selection.has(id);
  if (!was) select(id);
  if (f.track.locked) return;
  const r = c.getBoundingClientRect(), g = Math.min(GRIP, r.width / 4);
  if (e.clientX < r.left + g) trim(e, f, 'start');
  else if (e.clientX > r.right - g) trim(e, f, 'end');
  else move(e, f, () => { if (was && S.selection.size > 1) select(id); });
}

function grab(e) {
  e.preventDefault();
  const x = scroller.scrollLeft, y = scroller.scrollTop;
  track(e, { move: (ev) => { scroller.scrollLeft = x - ev.clientX + e.clientX; scroller.scrollTop = y - ev.clientY + e.clientY; } });
}

function scrub(e) {
  const targets = snapTargets(new Set(), true);
  const to = (ev) => { const t = timeAt(ev.clientX); seek(ev.shiftKey ? snapTo([t], targets)?.t ?? t : t); };
  to(e);
  withEdges(e, { move: to });
}

function sweep(e) {
  const x0 = timeAt(e.clientX), y0 = yAt(e.clientY), keep = e.shiftKey || e.ctrlKey ? [...S.selection] : [];
  let on = false;
  withEdges(e, {
    move: (ev) => {
      if (!on && Math.hypot(ev.clientX - e.clientX, ev.clientY - e.clientY) < 4) return;
      on = true;
      const x1 = timeAt(ev.clientX), y1 = Math.max(0, yAt(ev.clientY));
      const [a, b] = [Math.min(x0, x1), Math.max(x0, x1)], [t, u] = [Math.min(y0, y1), Math.max(y0, y1)];
      marquee.hidden = false;
      Object.assign(marquee.style, { transform: `translate(${HEAD + a * pps}px, ${RULER + t}px)`, width: (b - a) * pps + 'px', height: u - t + 'px' });
      const hit = rows.filter((r) => r.y < u && r.y + r.h > t).flatMap((r) => r.track.clips.filter((c) => c.start < b && end(c) > a).map((c) => c.id));
      select([...new Set([...keep, ...hit])]);
    },
    up: () => { marquee.hidden = true; if (!on) { select([]); seek(x0); } },
  });
}

/** Like `track`, and scrolls while the pointer rests near a side. */
function withEdges(e, h2) {
  let last = e, id = 0;
  const step = () => {
    const l = last.clientX - box.left - HEAD, r = box.left + scroller.clientWidth - last.clientX;
    const v = l < 24 ? -(24 - l) / 3 : r < 40 ? (40 - r) / 3 : 0;
    const y1 = last.clientY - box.top - RULER, y2 = box.top + scroller.clientHeight - last.clientY;
    const vy = h2.vertical ? (y1 < 14 ? -4 : y2 < 14 ? 4 : 0) : 0;
    if ((v && (v > 0 || scroller.scrollLeft > 0)) || vy) { scroller.scrollLeft += clamp(v, -24, 24); scroller.scrollTop += vy; h2.move(last); }
    id = requestAnimationFrame(step);
  };
  id = requestAnimationFrame(step);
  const stop = () => { cancelAnimationFrame(id); };
  track(e, {
    on: scroller,
    move: (ev) => { last = ev; h2.move(ev); },
    up: (ev) => { stop(); h2.up?.(ev); },
    cancel: () => { stop(); (h2.cancel || h2.up)?.(); },
  });
}

/* ---- Snapping ------------------------------------------------------------------------------------ */
function snapTargets(skip, noPlayhead) {
  const out = new Set([0]);
  if (!noPlayhead) out.add(S.time);
  for (const t of S.project.tracks) for (const c of t.clips) if (!skip.has(c.id)) { out.add(c.start); out.add(end(c)); }
  return [...out];
}
function snapTo(edges, targets) {
  let best = null, room = SNAP / pps;
  for (const e of edges) for (const t of targets) { const d = Math.abs(t - e); if (d < room) { room = d; best = { t, by: t - e }; } }
  return best;
}
const snapping = (e) => prefs.snap !== e.altKey;
function showGuide(t) {
  guide.hidden = t == null;
  if (t == null) return;
  guide.style.transform = `translateX(${HEAD + t * pps}px)`;
  guideLabel.textContent = timecode(t, fps());
}

/* ---- Moving ---------------------------------------------------------------------------------------- */
function move(e, f, click) {
  const items = selected().filter((x) => !x.track.locked);
  begin(e, items.map((x) => ({ clip: x.clip, ti: x.ti })), f.ti, timeAt(e.clientX), {
    click,
    drop: (d, dt) => {
      const n = items.length > 1 ? plural(items.length, 'clip') : 'clip';
      if (d.cut) return insert(items.map((x) => x.clip), d);
      const ops = [];
      let to = null;
      if (d.fresh != null) { to = 'track'; while (S.project.tracks.some((t) => t.id === to || t.clips.some((c) => c.id === to))) to = 'track' + ((parseInt(to.slice(5)) || 0) + 1); ops.push({ op: 'addTrack', id: to, index: d.fresh }); }
      for (const x of items) {
        const o = d.over.get(x.clip.id), t = to || S.project.tracks[o.ti].id;
        if (o.start !== x.clip.start || t !== x.track.id) ops.push({ op: 'move', id: x.clip.id, start: round(o.start, 6), ...(t !== x.track.id && { track: t }) });
      }
      if (to) { const from = items[0].track; if (from.clips.length === items.length && !from.name) ops.push({ op: 'removeTrack', id: from.id }); }
      edit(ops, `Move ${n}`);
    },
  });
}

/** Shared by clips already here and by items carried in from the library. */
function begin(e, items, from, grabT, o) {
  const skip = new Set(items.map((i) => i.clip.id));
  const a0 = Math.min(...items.map((i) => i.clip.start)), b0 = Math.max(...items.map((i) => end(i.clip)));
  const targets = snapTargets(skip);
  const oneTrack = items.every((i) => i.ti === items[0].ti);
  let started = false;
  const go = (ev) => {
    if (!started && Math.hypot(ev.clientX - e.clientX, ev.clientY - e.clientY) < 4) return;
    if (!started) { started = true; el.classList.add('dragging'); }
    let dt = Math.max(-a0, snapFrame(a0 + timeAt(ev.clientX) - grabT) - a0);
    const hit = snapping(ev) && snapTo([a0 + dt, b0 + dt], targets);
    if (hit) dt += hit.by;
    D = settle(items, from, dt, yAt(ev.clientY), oneTrack, skip, prefs.ripple !== (ev.ctrlKey || ev.metaKey));
    showGuide(D.cut != null ? null : hit && Math.abs(D.dt - dt) < 1e-6 ? hit.t : null);
    showInsert();
    paint();
  };
  const stop = () => { D = null; showGuide(null); showInsert(); el.classList.remove('dragging'); paint(); };
  withEdges(e, {
    vertical: true, move: go,
    up: () => { const d = D; stop(); if (!started) o.click?.(); else if (d) o.drop(d); },
    cancel: stop,
  });
}

/** Decides where dragged clips land: this track, a free gap, a new track, or an insertion point. */
function settle(items, from, dt, y, oneTrack, skip, ripple) {
  const tracks = S.project.tracks, lead = items[0].clip;
  const row = rowAt(y);
  const d = { dt, over: new Map(), fresh: null, cut: null };
  const put = (shift, ti) => items.forEach((i) => d.over.set(i.clip.id, { start: Math.max(0, i.clip.start + shift), ti: ti ?? i.ti + step }));
  let step = row ? row.ti - from : 0;
  if (!oneTrack && !items.every((i) => tracks[i.ti + step] && act.accepts(tracks[i.ti + step], i.clip))) step = 0;
  const target = oneTrack ? row?.track : null;

  const fresh = (index) => {
    d.fresh = index;
    const near = rows.find((r) => r.ti === Math.min(index, tracks.length - 1)) || { h: 30, ti: 0 };
    items.forEach((i) => d.over.set(i.clip.id, { start: Math.max(0, i.clip.start + dt), ti: near.ti, y: clamp(y - 14, -4, 1e6), h: 30 }));
    return d;
  };
  if (oneTrack) {
    if (!rows.length || y < 0) return fresh(tracks.length);
    if (!row) return fresh(0);
    if (row.track.locked || !items.every((i) => act.accepts(row.track, i.clip))) {
      return fresh(lead.type === 'audio' ? 0 : row.ti + (y < row.y + row.h / 2 ? 1 : 0));
    }
    // Close to a border between two rows: open a new track there.
    if (row.ti !== from && y - row.y < 5) return fresh(row.ti + 1);
    if (ripple) {
      const rest = target.clips.filter((c) => !skip.has(c.id));
      const mid = lead.start + dt;
      const i = rest.findIndex((c) => c.start + c.duration / 2 > mid);
      d.cut = { track: target.id, before: i < 0 ? null : rest[i].id, t: i < 0 ? (rest.length ? end(rest.at(-1)) : mid) : rest[i].start };
      put(dt, row.ti);
      return d;
    }
  }
  const free = (shift) => items.every((i) => { const t = tracks[i.ti + step]; return i.clip.start + shift >= -1e-6 && act.isFree(t, i.clip.start + shift, end(i.clip) + shift, skip); });
  if (items.every((i) => tracks[i.ti + step]) && !free(dt)) {
    // Slide to the nearest place that fits; if that is far, use a track of its own.
    let best = null;
    for (const i of items) for (const c of tracks[i.ti + step].clips) if (!skip.has(c.id)) {
      for (const s of [end(c) - i.clip.start, c.start - end(i.clip)]) if (Math.abs(s - dt) < Math.abs((best ?? Infinity) - dt) && free(s)) best = s;
    }
    if (best != null && Math.abs(best - dt) * pps < 60) { d.dt = dt = best; }
    else if (oneTrack) return fresh(row.ti + 1);
    else { step = 0; dt = d.dt = free(dt) ? dt : 0; }
  }
  put(dt);
  return d;
}

function showInsert() {
  insertLine.hidden = D?.fresh == null;
  if (D?.fresh != null) {
    const r = rows.find((q) => q.ti === D.fresh - 1);
    const y = r ? r.y : rows.length ? rows.at(-1).y + rows.at(-1).h : 0;
    insertLine.style.transform = `translate(${sx}px, ${RULER + y - 1}px)`;
  }
  el.classList.toggle('cutting', D?.cut != null);
  if (D?.cut) showGuide(D.cut.t);
}

/** Drops clips between two others; what follows makes room and the old gap closes. */
function insert(clips, d) {
  const total = clips.reduce((n, c) => n + c.duration, 0), ids = new Set(clips.map((c) => c.id));
  const ops = [];
  for (const t of S.project.tracks) {
    const has = t.clips.some((c) => ids.has(c.id));
    if (!has && t.id !== d.cut.track) continue;
    let shift = 0, at = null;
    const place = (from) => { let p = from; for (const c of clips) { ops.push({ op: 'move', id: c.id, start: round(p, 6), track: t.id }); p += c.duration; } shift += total; };
    let edge = 0;
    for (const c of t.clips) {
      if (ids.has(c.id)) { shift -= c.duration; continue; }
      if (t.id === d.cut.track && c.id === d.cut.before) { place(c.start + shift); at = true; }
      if (Math.abs(shift) > 1e-6) ops.push({ op: 'move', id: c.id, start: round(Math.max(0, c.start + shift), 6) });
      edge = end(c) + shift;
    }
    if (t.id === d.cut.track && !at) place(edge);
  }
  edit(ops, 'Insert clip');
}

/* ---- Trimming ----------------------------------------------------------------------------------------- */
function trim(e, f, side) {
  const { clip, track: t } = f;
  const lim = act.limits(clip), least = 1 / fps();
  const others = t.clips.filter((c) => c.id !== clip.id);
  const prev = Math.max(0, ...others.filter((c) => end(c) <= clip.start + 1e-4).map(end));
  const next = Math.min(Infinity, ...others.filter((c) => c.start >= end(clip) - 1e-4).map((c) => c.start));
  const targets = snapTargets(new Set([clip.id]));
  const g = gesture(side === 'start' ? 'Trim start' : 'Trim end');
  const x0 = e.clientX, t0 = timeAt(e.clientX), from = side === 'start' ? clip.start : end(clip);
  let moved = false;
  el.classList.add('trimming');
  const finish = () => { el.classList.remove('trimming'); showGuide(null); status.textContent = ''; };
  withEdges(e, {
    move: (ev) => {
      if (!moved && Math.abs(ev.clientX - x0) < 2) return;
      moved = true;
      const ripple = prefs.ripple !== (ev.ctrlKey || ev.metaKey);
      let to = snapFrame(from + timeAt(ev.clientX) - t0);
      const hit = snapping(ev) && snapTo([to], targets);
      if (hit) to = hit.t;
      const ops = [];
      if (side === 'start') {
        to = clamp(to, Math.max(ripple ? -Infinity : prev, lim.min), end(clip) - least);
        if (!ripple) ops.push({ op: 'trim', id: clip.id, start: Math.max(0, to), end: end(clip) });
        else {
          // The clip stays where it starts; its content and everything after it slide.
          const gap = to - clip.start;
          if (gap < 0) ops.push({ op: 'move', id: clip.id, start: clip.start - gap }, { op: 'trim', id: clip.id, start: clip.start, end: end(clip) - gap });
          else ops.push({ op: 'trim', id: clip.id, start: to, end: end(clip) });
          ops.push(...act.rippleAfter(t, clip, gap, gap > 0));
        }
      } else {
        to = clamp(to, clip.start + least, Math.min(ripple ? Infinity : next, lim.max));
        ops.push({ op: 'trim', id: clip.id, start: clip.start, end: to });
        if (ripple) ops.push(...act.rippleAfter(t, clip, end(clip) - to));
      }
      showGuide(hit && hit.t === to ? hit.t : null);
      const by = to - from;
      status.textContent = `${by < 0 ? '-' : '+'}${timecode(Math.abs(by), fps())}, ${timecode(side === 'start' ? end(clip) - to : to - clip.start, fps())} long${to === lim.max || to === lim.min ? ', no more footage' : ''}`;
      g.update(ops);
    },
    up: () => { finish(); g.commit(); },
    cancel: () => { finish(); g.cancel(); },
  });
}

/* ---- Bringing things in from the library --------------------------------------------------------------- */
/** Starts carrying a library clip; `ghost` follows the pointer until it enters the timeline. */
export function carry(e, clip, ghost, onclick) {
  if (e.button) return;
  let started = false, inside = false;
  const src = e.currentTarget;
  const items = [{ clip: { ...clip, id: ' new', start: 0 }, ti: S.project.tracks.length - 1 }];
  const over = (ev) => { box = scroller.getBoundingClientRect(); return ev.clientX > box.left + HEAD - 30 && ev.clientX < box.right && ev.clientY > box.top && ev.clientY < box.bottom; };
  const targets = snapTargets(new Set());
  const stop = () => { D = null; ghost.remove(); showGuide(null); showInsert(); el.classList.remove('dragging', 'receiving'); fly?.remove(); paint(); };
  let fly = null;
  track(e, {
    on: src,
    move: (ev) => {
      if (!started) { if (Math.hypot(ev.clientX - e.clientX, ev.clientY - e.clientY) < 5) return; started = true; ghost.classList.add('ghost'); document.body.append(ghost); el.classList.add('receiving'); }
      ghost.style.transform = `translate(${ev.clientX + 10}px, ${ev.clientY + 10}px)`;
      inside = over(ev);
      ghost.classList.toggle('away', inside);
      if (!inside) { D = null; fly?.remove(); fly = null; showGuide(null); showInsert(); paint(); return; }
      const dur = items[0].clip.duration;
      let t = snapFrame(timeAt(ev.clientX));
      const hit = snapping(ev) && snapTo([t, t + dur], targets);
      if (hit) t += hit.by;
      D = settle(items, items[0].ti, t, yAt(ev.clientY), true, new Set(), prefs.ripple !== ev.ctrlKey);
      const o = D.over.get(items[0].clip.id);
      const r = rows.find((q) => q.ti === o.ti);
      fly ||= inner.appendChild(h('div', { class: 'clip fly', data: { kind: items[0].clip.type } }, h('span', { class: 'clip-label' }, icon(KIND_ICON[items[0].clip.type], 14), h('span', { class: 'one' }, act.clipName(items[0].clip)))));
      Object.assign(fly.style, { transform: `translate(${HEAD + o.start * pps}px, ${RULER + (o.y ?? r?.y ?? 0) + 1}px)`, width: Math.max(12, dur * pps - 1) + 'px', height: (o.h ?? r?.h ?? 30) - 3 + 'px' });
      showGuide(hit ? hit.t : null);
      showInsert();
    },
    up: () => {
      const d = D;
      stop();
      if (!started) return onclick?.();
      if (!inside || !d) return;
      const o = d.over.get(items[0].clip.id);
      const made = { ...clip, start: round(o.start, 6) };
      if (d.cut) {
        const t = S.project.tracks.find((x) => x.id === d.cut.track), at = d.cut.t;
        const ops = t.clips.filter((c) => c.start >= at - 1e-4).map((c) => ({ op: 'move', id: c.id, start: round(c.start + clip.duration, 6) }));
        const fresh = { ...made, start: at, id: newId(clip.type) };
        delete fresh.track;
        edit([...ops, { op: 'add', track: t.id, clip: fresh }], 'Insert clip');
        select(fresh.id);
      } else act.place(made, d.fresh != null ? { index: d.fresh } : { track: S.project.tracks[o.ti].id });
    },
    cancel: stop,
  });
}
const newId = (stem) => { let n = 1; while (find(S.project, stem + n)) n++; return stem + n; };

/** Carries an effect, filter or transition onto a clip. */
export function carryLook(e, ghost, drop, click) {
  if (e.button) return;
  let started = false, over = null;
  const stop = () => { ghost.remove(); over?.classList.remove('target'); };
  track(e, {
    move: (ev) => {
      if (!started && Math.hypot(ev.clientX - e.clientX, ev.clientY - e.clientY) < 5) return;
      if (!started) { started = true; ghost.classList.add('ghost'); document.body.append(ghost); }
      ghost.style.transform = `translate(${ev.clientX + 12}px, ${ev.clientY + 12}px)`;
      const c = document.elementFromPoint(ev.clientX, ev.clientY)?.closest('.clip:not(.locked):not([data-kind="audio"])');
      if (c !== over) { over?.classList.remove('target'); over = c; c?.classList.add('target'); }
    },
    up: () => { const id = over?.dataset.id; stop(); if (!started) click(); else if (id) { select(id); drop(id); } },
    cancel: stop,
  });
}

function addMenu(at) {
  const add = (o) => () => act.place({ start: S.time, duration: 4, ...o });
  const has = (k) => S.schema.kinds.includes(k);
  menu([
    { label: 'Text', icon: 'text', run: add({ type: 'text', text: 'Your text', size: 96, weight: 700, duration: 3 }) },
    { label: 'Shape', icon: 'shape', run: () => emit('panel', 'elements') },
    { label: 'Captions', icon: 'captions', run: () => emit('panel', 'captions') },
    has('camera') && { label: 'Camera', icon: 'camera', note: 'Moves the view of everything below', run: add({ type: 'camera' }) },
    has('adjust') && { label: 'Adjustment', icon: 'adjust', note: 'Colour and effects for everything below', run: add({ type: 'adjust' }) }, '-',
    { label: 'Files', icon: 'upload', keys: keysOf('import'), run: () => emit('import') },
    { label: 'Empty track', icon: 'plus', run: () => act.addTrack() },
  ], at);
}

/** Where files dropped from the desktop would land. */
export function dropPoint(e) {
  box = scroller.getBoundingClientRect();
  if (e.clientX < box.left + HEAD || e.clientX > box.right || e.clientY < box.top || e.clientY > box.bottom) return null;
  return { t: snapFrame(timeAt(e.clientX)) };
}

/* ---- Keyframe lane ------------------------------------------------------------------------------------- */
let laneFor = null;
function drawLane() {
  const f = prefs.keyLane && !S.playing ? only() : prefs.keyLane && laneFor ? only() : null;
  const names = f ? Object.keys(f.clip.keys || {}) : [];
  laneFor = names.length ? f.clip.id : null;
  lane.hidden = !names.length;
  if (!names.length) { lane.replaceChildren(); return; }
  const { clip } = f;
  fill(lane, names.slice(0, 6).map((name) => {
    const add = iconButton('key', 'Add or remove a keyframe here', () => act.toggleKey(name), { size: 14 });
    const val = h('span', { class: 'kf-val' });
    const row = h('div', { class: 'kf', data: { name } }, h('div', { class: 'kf-head' }, h('span', { class: 'kf-name' }, act.label(name)), val, add),
      h('div', { class: 'kf-track', style: { transform: `translateX(${clip.start * pps}px)`, width: clip.duration * pps + 'px' } }, clip.keys[name].map((k, i) => {
        const on = S.key?.id === clip.id && S.key.name === name && S.key.i === i;
        return h('button', { type: 'button', class: 'kf-dot' + (on ? ' on' : ''), style: { transform: `translateX(${k.t * pps}px)` }, data: { i }, 'aria-label': `${act.label(name)} ${k.v} at ${timecode(clip.start + k.t, fps())}`,
          onkeydown: (e) => {
            const d = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
            if (!d) return;
            e.preventDefault(); e.stopPropagation();
            act.setKey({ id: clip.id, name, i }, { t: clamp(round(k.t + d / fps(), 4), 0, clip.duration) });
          } });
      })));
    row.val = val; row.add = add;
    return row;
  }));
  laneValues();
}
function laneValues() {
  if (lane.hidden) return;
  const f = only();
  if (!f) return;
  for (const row of lane.children) {
    const v = act.valueOf(f.clip, row.dataset.name);
    row.val.textContent = typeof v === 'number' ? round(v, 2) : v ?? '';
    row.add.classList.toggle('lit', act.keyAt(f.clip, row.dataset.name) >= 0);
  }
}
function pressLane(e) {
  const row = e.target.closest('.kf'), dot = e.target.closest('.kf-dot'), f = only();
  if (!row || !f || e.clientX - box.left < HEAD) return;
  const key = dot && { id: f.clip.id, name: row.dataset.name, i: +dot.dataset.i };
  if (!dot) return scrub(e);
  S.key = key;
  drawLane();
  const from = f.clip.keys[key.name][key.i].t, g = gesture('Move keyframe', true);
  let at = key;
  withEdges(e, {
    move: (ev) => {
      if (Math.abs(ev.clientX - e.clientX) < 3 && at === key) return;
      let t = snapFrame(f.clip.start + from + (ev.clientX - e.clientX) / pps);
      if (snapping(ev)) t = snapTo([t], [S.time])?.t ?? t;
      at = { ...key, moved: true };
      const fresh = { ...f.clip.keys[key.name][key.i], t: clamp(round(t - f.clip.start, 4), 0, f.clip.duration) };
      const list = f.clip.keys[key.name].map((k, i) => (i === key.i ? fresh : k)).sort((a, b) => a.t - b.t);
      S.key = { ...key, i: list.indexOf(fresh) };
      g.update([{ op: 'set', id: key.id, props: { keys: { ...f.clip.keys, [key.name]: list } } }]);
    },
    up: () => { g.commit(); if (at === key) seek(f.clip.start + from); },
    cancel: () => { S.key = key; g.cancel(); },
  });
}

/* ---- Menus ------------------------------------------------------------------------------------------------ */
function context(e) {
  e.preventDefault();
  box = scroller.getBoundingClientRect();
  const at = { x: e.clientX, y: e.clientY }, c = e.target.closest('.clip'), dot = e.target.closest('.kf-dot'), th = e.target.closest('.th');
  if (dot) {
    const key = { id: only().clip.id, name: dot.closest('.kf').dataset.name, i: +dot.dataset.i };
    const now = only().clip.keys[key.name][key.i].ease || 'inOut';
    return import('./fields.js').then(({ easeOptions }) => menu([{ head: 'Curve into this keyframe' }, ...easeOptions(S.schema.eases).map((o) => ({ label: o.label, art: o.art, checked: o.value === now, run: () => act.setKey(key, { ease: o.value }) })), '-', { label: 'Delete keyframe', icon: 'trash', danger: true, run: () => act.removeKey(key) }], at));
  }
  if (th) return trackMenu(rows.find((r) => r.ti === +th.parentNode.dataset.ti), at, th);
  if (c) { if (!S.selection.has(c.dataset.id)) select(c.dataset.id); return clipMenu(at); }
  if (e.target.closest('.tl-ruler,.tl-lane')) return;
  const t = snapFrame(timeAt(e.clientX));
  menu([
    { label: 'Paste here', icon: 'copy', keys: keysOf('paste'), disabled: !act.canPaste(), run: () => act.paste(t) },
    { label: 'Move playhead here', run: () => seek(t) }, '-',
    { label: 'Add track', icon: 'plus', run: () => act.addTrack() },
    { label: 'Add files', icon: 'upload', keys: keysOf('import'), run: () => emit('import') },
  ], at);
}

export function clipMenu(at) {
  const list = selected(), one = list.length === 1 && list[0].clip, locked = list.every((f) => f.track.locked);
  const hidden = list.every((f) => f.clip.hidden);
  menu([
    { label: 'Split at playhead', icon: 'split', keys: keysOf('split'), disabled: locked, run: act.split },
    { label: 'Trim start to playhead', icon: 'trimStart', keys: keysOf('trimStart'), disabled: locked, run: () => act.trimTo('start') },
    { label: 'Trim end to playhead', icon: 'trimEnd', keys: keysOf('trimEnd'), disabled: locked, run: () => act.trimTo('end') }, '-',
    { label: 'Cut', keys: keysOf('cut'), disabled: locked, run: act.cut },
    { label: 'Copy', icon: 'copy', keys: keysOf('copy'), run: act.copy },
    { label: 'Paste', keys: keysOf('paste'), disabled: !act.canPaste(), run: () => act.paste() },
    { label: 'Duplicate', icon: 'duplicate', keys: keysOf('duplicate'), run: act.duplicate }, '-',
    one && (one.type === 'video' || one.type === 'audio') && { label: 'Make captions from this', icon: 'captions', run: () => emit('transcribe', one.src) },
    one && one.type === 'captions' && { label: 'Edit transcript', icon: 'captions', run: () => emit('panel', 'captions') },
    { label: hidden ? 'Show' : 'Hide', icon: hidden ? 'eye' : 'eyeOff', disabled: locked, run: () => act.setProp('hidden', hidden ? null : true) },
    { label: 'Ask the assistant about this', icon: 'chat', run: () => emit('ask') }, '-',
    { label: 'Delete', icon: 'trash', keys: keysOf('delete'), danger: true, disabled: locked, run: () => act.remove(false) },
    { label: 'Delete and close gap', keys: keysOf('rippleDelete'), danger: true, disabled: locked, run: () => act.remove(true) },
  ], at);
}

function trackMenu(r, at, th) {
  const t = r.track, n = S.project.tracks.length;
  menu([
    { label: 'Rename', run: () => rename(r, th.querySelector('.th-name')) },
    { label: 'Select all clips', disabled: !t.clips.length, run: () => select(t.clips.map((c) => c.id)) }, '-',
    { label: 'Move up', disabled: r.ti === n - 1, run: () => act.moveTrack(t, r.ti + 1) },
    { label: 'Move down', disabled: r.ti === 0, run: () => act.moveTrack(t, r.ti - 1) },
    { label: 'Add track above', icon: 'plus', run: () => act.addTrack(r.ti + 1) }, '-',
    { label: t.clips.length ? `Delete track and ${plural(t.clips.length, 'clip')}` : 'Delete track', icon: 'trash', danger: true, disabled: t.locked, run: () => edit([{ op: 'removeTrack', id: t.id }], 'Delete track') },
  ], at);
}
