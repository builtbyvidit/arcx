// The inspector is generated from the schema. This file only decides grouping,
// order and which control suits a property; anything new lands in "More".
import * as act from './actions.js';
import * as F from './fields.js';
import { upload } from './api.js';
import { fail, menu } from './float.js';
import { S, edit, emit, fps, on, selected } from './store.js';
import { lookName } from './captions.js';
import { toneCurve, wheels } from './grade.js';
import { effectStack, fontButton, lookButton } from './looks.js';
import { KIND_ICON, base, button, clock, fill, h, icon, iconButton, plural, round, timecode, title } from './util.js';
import { clipMenu } from './timeline.js';

const GROUPS = [
  ['Content', ['text', 'src', ['from', 'to'], ['prefix', 'suffix'], 'decimals', 'chart', 'data', 'words', 'style', 'maxWords', 'shape', 'points', 'path', 'draw']],
  ['Type', ['font', ['size', 'weight'], ['tracking', 'lineHeight'], 'align', ['italic', 'uppercase'], 'highlight']],
  ['Fill and outline', ['fill', 'stroke', 'strokeWidth', 'background', 'padding']],
  ['Placement', [['x', 'y'], ['w', 'h'], ['scale', 'rotation'], 'opacity', 'anchor', 'fit', ['focusX', 'focusY']]],
  ['Sound', ['volume', ['fadeIn', 'fadeOut'], 'duck']],
  ['Animation', ['enter', 'exit', 'transition']],
  ['Timing', ['start,duration', ['trim', 'speed'], 'loop']],
  ['Edges and blend', ['blend', 'radius', 'blur', 'shadow']],
  ['Effects', ['effects']],
  ['Colour', ['filter', 'mix', 'exposure', 'contrast', 'highlights', 'shadows', 'saturation', 'temperature', 'tint']],
  ['Grading', ['lift', 'curve', 'brightness', 'hue', 'vignette', 'lut']],
  ['3D', [['tiltX', 'tiltY'], 'z', ['extrude', 'extrudeColor']]],
  ['Mask and green screen', ['mask', 'feather', 'key', 'keyRange']],
];
const FIRST = ['Effects', 'Colour', 'Grading'];
const PLACED = new Set(['name', 'hidden', 'gamma', 'gain', ...GROUPS.flatMap(([, l]) => l.flat())]);
const CLOSED = new Set(['Edges and blend', 'Effects', 'Colour', 'Grading', '3D', 'Mask and green screen']);

/** How a number reads best: percent, degrees, seconds. */
const NUM = {
  scale: { times: 100, unit: '%', step: 0.01 }, opacity: { times: 100, unit: '%', step: 0.01 }, rotation: { unit: '°', digits: 1 }, volume: { times: 100, unit: '%', step: 0.01 },
  draw: { times: 100, unit: '%', step: 0.01 }, focusX: { times: 100, unit: '%', step: 0.01 }, focusY: { times: 100, unit: '%', step: 0.01 }, vignette: { times: 100, step: 0.01 },
  brightness: { times: 100, step: 0.01 }, contrast: { times: 100, step: 0.01 }, saturation: { times: 100, step: 0.01 }, temperature: { times: 100, step: 0.01 },
  trim: { unit: ' s', step: 0.05, digits: 2 }, fadeIn: { unit: ' s', step: 0.05, digits: 2 }, fadeOut: { unit: ' s', step: 0.05, digits: 2 }, speed: { unit: 'x', step: 0.05, digits: 2 },
  lineHeight: { step: 0.01, digits: 2 }, tracking: { step: 0.005, digits: 3 }, weight: { step: 100 }, blur: { step: 0.5, digits: 1 }, tiltX: { unit: '°', digits: 1 }, tiltY: { unit: '°', digits: 1 }, z: { step: 5 }, extrude: { step: 1 }, mix: { times: 100, unit: '%', step: 0.01, digits: 0 }, exposure: { step: 0.02, digits: 2 }, hue: { unit: '°', digits: 0 }, highlights: { times: 100, step: 0.01 }, shadows: { times: 100, step: 0.01 }, tint: { times: 100, step: 0.01 }, feather: { times: 100, unit: '%', step: 0.01, digits: 0 }, keyRange: { times: 100, unit: '%', step: 0.01, digits: 0 }, radius: {}, strokeWidth: { step: 0.5, digits: 1 },
};
for (const n of ['focusX', 'focusY', 'opacity', 'scale', 'volume', 'draw', 'vignette', 'brightness', 'contrast', 'saturation', 'temperature', 'highlights', 'shadows', 'tint']) NUM[n].digits = 0;
const SLIDE = new Set(['opacity', 'volume', 'brightness', 'contrast', 'saturation', 'temperature', 'vignette', 'draw', 'focusX', 'focusY', 'mix', 'exposure', 'highlights', 'shadows', 'tint', 'hue', 'feather', 'keyRange']);

const PREFIX = { x: 'X', y: 'Y', w: 'W', h: 'H', focusX: 'X', focusY: 'Y', tiltX: 'X', tiltY: 'Y' };

let root, sig = '', live = [];
const shut = new Set((() => { try { return JSON.parse(localStorage.getItem('arcx.shut')) || [...CLOSED]; } catch { return [...CLOSED]; } })());

export function createInspector() {
  root = h('div', { class: 'insp', role: 'region', 'aria-label': 'Inspector' });
  on('project selection media', draw);
  on('time', () => { if (!S.playing) refresh(); });
  on('play', () => { if (!S.playing) refresh(); });
  return root;
}
export function redraw() { sig = ''; draw(); }

const clips = () => selected().map((f) => f.clip);

/** Rebuilds only when the kind of selection changes; otherwise values are updated in place. */
function draw() {
  if (!S.project || !S.schema.fields.length) return;
  const list = clips();
  const next = list.length ? list.map((c) => c.id + c.type).join() + (list[0].shape || '') + ['enter', 'exit', 'transition'].map((k) => list[0][k]?.type || '') + (list[0].shadow ? 1 : 0) + act.trackTouch(list[0]) : 'project';
  if (next !== sig) { sig = next; live = []; const y = root.scrollTop; fill(root, list.length ? clipPanel(list) : projectPanel()); root.scrollTop = y; }
  refresh();
}
function refresh() { const list = clips(); for (const fn of live) fn(list); }

function group(name, rows, own = '') {
  rows = rows.filter(Boolean);
  if (!rows.length) return null;
  // A camera or an adjustment is only these groups, so there they start open.
  const key = own + name, d = h('details', { class: 'grp-box', open: !shut.has(key) }, h('summary', null, icon('right', 14), h('span', null, name)), h('div', { class: 'grp-rows' }, rows));
  d.addEventListener('toggle', () => { d.open ? shut.delete(key) : shut.add(key); localStorage.setItem('arcx.shut', JSON.stringify([...shut])); });
  return d;
}

/* ---- Clips --------------------------------------------------------------------------- */
function clipPanel(list) {
  const kinds = new Set(list.map((c) => c.type)), one = list.length === 1 ? list[0] : null;
  const fields = S.schema.fields.filter((f) => [...kinds].every((k) => act.applies(f, k)));
  const has = new Map(fields.map((f) => [f.name, f]));
  const row = (item) => {
    if (item === 'start,duration') return one ? timing() : null;
    const names = [].concat(item).filter((n) => has.has(n));
    if (!names.length) return null;
    if (names.length === 2) return pair(names.map((n) => has.get(n)));
    return single(has.get(names[0]), list);
  };
  const title2 = one ? F.text({ label: 'Clip name', value: act.clipName(one), onchange: (v) => act.setProp('name', v.trim() || null) }) : h('h2', null, plural(list.length, 'clip'));
  title2.classList.add('insp-name');
  if (one) live.push(([c]) => c && title2.set(act.clipName(c)));
  const more = iconButton('more', 'More actions', () => clipMenu(more));
  const eye = iconButton('eye', 'Hide', () => act.setProp('hidden', clips().every((c) => c.hidden) ? null : true));
  live.push((l) => { const off = l.every((c) => c.hidden); eye.replaceChildren(icon(off ? 'eyeOff' : 'eye')); eye.dataset.tip = off ? 'Show' : 'Hide'; eye.setAttribute('aria-label', eye.dataset.tip); });
  const order = kinds.has('adjust') ? [...GROUPS].sort((a, b) => FIRST.includes(b[0]) - FIRST.includes(a[0])) : GROUPS;
  const rest = fields.filter((f) => !PLACED.has(f.name));
  return [
    h('header', { class: 'insp-head' }, h('span', { class: 'insp-kind', style: { '--k': `var(--k-${one ? one.type : 'none'})` } }, icon(one ? KIND_ICON[one.type] : 'duplicate', 16)), title2, eye, more),
    ...order.map(([name, items]) => group(name, items.map(row), /^(camera|adjust)$/.test(one?.type) ? one.type + ' ' : '')),
    group('More', rest.map((f) => single(f, list))),
  ];
}

/** Shared behaviour of a property: read, mixed, unset, and write. */
function bind(f, make) {
  const el = make({
    label: act.label(f.name), min: f.min, max: f.max,
    oninput: (v) => act.previewProp(f.name, v), onchange: (v) => act.setProp(f.name, v), oncancel: act.cancelProp,
  });
  live.push((list) => {
    if (!list.length) return;
    const vals = list.map((c) => act.valueOf(c, f.name));
    const mixed = vals.some((v) => JSON.stringify(v) !== JSON.stringify(vals[0]));
    el.set(vals[0] ?? act.defaultOf(f.name), { mixed, unset: vals.every((v) => v === undefined) });
  });
  return el;
}

function control(f) {
  const o = NUM[f.name] || {};
  switch (f.type) {
    case 'number': return bind(f, (p) => F.number({ prefix: PREFIX[f.name], ...p, ...o, fallback: act.defaultOf(f.name) }));
    case 'length': return bind(f, (p) => F.number({ ...p, unit: 'len', digits: 0, placeholder: 'Auto', fallback: 0, prefix: PREFIX[f.name] }));
    case 'bool': return bind(f, (p) => F.toggle({ ...p, onchange: (v) => p.onchange(v || null) }));
    case 'paint': return bind(f, F.color);
    case 'option':
      if (f.name === 'align') return bind(f, (p) => F.segments({ ...p, options: [{ value: 'left', label: 'Left', icon: 'alignLeft' }, { value: 'center', label: 'Centre', icon: 'alignCenter' }, { value: 'right', label: 'Right', icon: 'alignRight' }] }));
      if (f.name === 'anchor') return bind(f, anchor);
      return bind(f, (p) => F.select({ ...p, options: f.options }));
    case 'string': return bind(f, (p) => F.text(p));
    default: {   // a kind of field this editor does not know yet: its plain value
      const el = bind(f, (p) => F.text({ ...p, oninput: null, onchange: (v) => { try { p.onchange(v === '' ? null : JSON.parse(v)); } catch { p.onchange(v); } } })), put = el.set;
      el.set = (v, s) => put(v && typeof v === 'object' ? JSON.stringify(v) : v, s);
      return el;
    }
  }
}

function keyButton(f) {
  if (!f.animates) return null;
  const b = h('button', { type: 'button', class: 'kb', onclick: () => act.toggleKey(f.name) }, icon('key', 14));
  live.push((list) => {
    const c = list.length === 1 ? list[0] : null;
    b.disabled = !c;
    const any = !!c?.keys?.[f.name], here = c && act.keyAt(c, f.name) >= 0;
    b.classList.toggle('any', any); b.classList.toggle('here', !!here);
    b.dataset.tip = here ? 'Remove keyframe' : any ? 'Add keyframe here' : 'Animate ' + act.label(f.name).toLowerCase();
    b.setAttribute('aria-label', b.dataset.tip); b.setAttribute('aria-pressed', String(!!here));
  });
  return b;
}

/** A property's name; double-click puts the default back. */
function name(f, text = act.label(f.name)) {
  return h('span', { class: 'lab', 'data-tip': f.doc, 'data-side': 'left', ondblclick: () => act.setProp(f.name, null) }, text);
}

function single(f, list) {
  const wide = { text: textBox, words: transcript, data: dataTable, shadow, enter: move, exit: move, transition: move, filter, effects: () => effectStack(live), lift: grading, curve: () => toneCurve(live), key: greenScreen, mask, lut, src: file, style: captionStyle, font, path: (g) => h('div', { class: 'row wide' }, name(g), control({ ...g, type: 'string' })) }[f.name];
  if (wide) return wide(f, list);
  let c = control(f);
  if (SLIDE.has(f.name)) {
    const n = c, lo = f.min, hi = f.name === 'volume' ? 2 : f.max;
    const s = F.slider({ label: act.label(f.name), min: lo, max: hi, value: 0, oninput: (v) => act.previewProp(f.name, round(v, 2)), onchange: (v) => act.setProp(f.name, round(v, 2)) });
    live.push((l) => { if (l.length && document.activeElement !== s) s.set(act.valueOf(l[0], f.name) ?? act.defaultOf(f.name) ?? 0); else if (l.length) s.set(act.valueOf(l[0], f.name) ?? act.defaultOf(f.name) ?? 0); });
    c = h('div', { class: 'with-slider' }, s, n);
  }
  return h('div', { class: 'row' }, name(f), c, keyButton(f));
}

function pair(fs) {
  const lab = { x: 'Position', w: 'Size', scale: 'Scale, turn', size: 'Size, weight', tracking: 'Spacing', focusX: 'Focus', trim: 'Skip, speed', fadeIn: 'Fade in, out', tiltX: 'Tilt', extrude: 'Thickness', from: 'From, to', prefix: 'Before, after', italic: 'Style' }[fs[0].name];
  if (fs[0].type === 'bool') return h('div', { class: 'row' }, h('span', { class: 'lab' }, lab), h('div', { class: 'two' }, fs.map((f) => {
    const b = h('button', { type: 'button', class: 'field tog', 'data-tip': f.doc, onclick: () => act.setProp(f.name, clips().every((c) => c[f.name]) ? null : true) }, h('span', { style: f.name === 'italic' ? { fontStyle: 'italic' } : null }, act.label(f.name)));
    live.push((l) => b.setAttribute('aria-pressed', String(l.length > 0 && l.every((c) => c[f.name]))));
    return b;
  })));
  return h('div', { class: 'row' }, h('span', { class: 'lab', 'data-tip': fs.map((f) => f.doc).join('. '), 'data-side': 'left', ondblclick: () => fs.forEach((f) => act.setProp(f.name, null)) }, lab),
    h('div', { class: 'two' }, fs.map((f) => h('div', { class: 'keyed' }, control(f), keyButton(f)))));
}

function timing() {
  const c = clips()[0];
  const mk = (label, read, write) => {
    const el = F.number({ label, unit: ' s', step: 1 / fps(), digits: 2, min: 0, onchange: write, oninput: () => {} });
    live.push(([x]) => x && el.set(read(x)));
    return el;
  };
  const cur = () => clips()[0];
  const edges = h('span', { class: 'fine' });
  live.push(([x]) => { if (x) edges.textContent = `${timecode(x.start, fps())} to ${timecode(x.start + x.duration, fps())}`; });
  return [h('div', { class: 'row' }, h('span', { class: 'lab' }, 'Start, length'), h('div', { class: 'two' },
    mk('Start', (x) => x.start, (v) => edit([{ op: 'move', id: cur().id, start: v }], 'Move clip')),
    mk('Length', (x) => x.duration, (v) => { const x = cur(), l = act.limits(x); edit([{ op: 'trim', id: x.id, start: x.start, end: Math.min(l.max, x.start + Math.max(1 / fps(), v)) }], 'Change length'); }))),
  c && h('div', { class: 'row' }, h('span', { class: 'lab' }), edges)];
}

function textBox(f) {
  const el = bind(f, (p) => F.text({ ...p, lines: 3 }));
  el.id = 'insp-text';
  return h('div', { class: 'row wide' }, el, h('small', { class: 'fine' }, 'Put *stars* around a word to give it the highlight colour.'));
}

function font(f) {
  return h('div', { class: 'row' }, name(f), bind(f, (p) => fontButton('Font', p.onchange)));
}

function captionStyle(f) {
  const b = h('button', { type: 'button', class: 'field sel', onclick: () => emit('panel', 'captions-style') });
  live.push((l) => { if (l.length) lookName(l[0].style || 'clean').then((n) => fill(b, h('span', { class: 'sel-label' }, n), icon('right', 14))); });
  return h('div', { class: 'row' }, name(f), b);
}

function transcript(f, list) {
  const n = h('span', { class: 'fine' });
  live.push((l) => { n.textContent = plural(l.reduce((a, c) => a + (c.words?.length || 0), 0), 'word'); });
  return h('div', { class: 'row' }, name(f), n, button('Edit transcript', () => emit('panel', 'captions'), { class: 'small' }));
}

function file(f, list) {
  const b = h('button', { type: 'button', class: 'field sel', 'aria-haspopup': 'menu', onclick: () => {
    const kind = clips()[0].type, now = clips()[0].src;
    menu([...S.media.filter((m) => m.kind === kind).map((m) => ({ label: base(m.src), note: m.kind === 'image' ? `${m.width} × ${m.height}` : clock(m.duration), checked: m.src === now, run: () => act.setProp('src', m.src) })), '-', { label: 'Add a file', icon: 'upload', run: () => emit('import') }], b, { width: b.offsetWidth });
  } });
  live.push((l) => { if (l.length) fill(b, h('span', { class: 'sel-label' }, l.every((c) => c.src === l[0].src) ? base(l[0].src) : 'Mixed'), icon('down', 14)); });
  return h('div', { class: 'row' }, name(f), b);
}

function anchor(p) {
  const spots = ['topLeft', 'top', 'topRight', 'left', 'center', 'right', 'bottomLeft', 'bottom', 'bottomRight'];
  const el = F.segments({ ...p, options: spots.map((s) => ({ value: s, label: '', tip: title(s) })) });
  [...el.children].forEach((b, i) => b.setAttribute('aria-label', title(spots[i])));
  el.classList.add('anchor');
  return el;
}

/** "dx dy blur colour" as four small controls. */
function shadow(f, list) {
  const read = (s) => { const m = /^\s*(-?[\d.]+)\s+(-?[\d.]+)\s+([\d.]+)\s+(.+)$/.exec(s || ''); return m ? [+m[1], +m[2], +m[3], m[4]] : null; };
  const on2 = !!list[0].shadow, cur = () => read(clips()[0]?.shadow) || [0, 8, 24, '#00000080'];
  const write = (i, v, send) => { const s = cur(); s[i] = v; send('shadow', s.join(' ')); };
  const sw = F.toggle({ label: 'Shadow', value: on2, onchange: (v) => act.setProp('shadow', v ? '0 8 24 #00000080' : null) });
  if (!on2) return h('div', { class: 'row' }, name(f), sw);
  const num = (i, prefix, label, o = {}) => { const el = F.number({ label, prefix, digits: 0, ...o, oninput: (v) => write(i, v, act.previewProp), onchange: (v) => write(i, v, act.setProp), oncancel: act.cancelProp }); live.push(() => el.set(cur()[i])); return el; };
  const c = F.color({ label: 'Shadow colour', gradient: false, oninput: (v) => write(3, v, act.previewProp), onchange: (v) => write(3, v, act.setProp) });
  live.push(() => c.set(cur()[3]));
  return [h('div', { class: 'row' }, name(f), sw),
    h('div', { class: 'row' }, h('span', { class: 'lab sub' }, 'Offset'), h('div', { class: 'two' }, num(0, 'X', 'Shadow X'), num(1, 'Y', 'Shadow Y'))),
    h('div', { class: 'row' }, h('span', { class: 'lab sub' }, 'Blur, colour'), h('div', { class: 'two' }, num(2, null, 'Shadow blur', { min: 0 }), c))];
}

const LENGTH = { typewriter: 1.2, words: 0.9, letters: 0.9, wipe: 0.6, pop: 0.45, fade: 0.35 };
function move(f, list) {
  const kind = f.name === 'transition' ? 'transition' : 'move';
  const read = (c) => c?.[f.name], cur = () => read(clips()[0]) || {}, text = list.every((c) => c.type === 'text');
  const btn = lookButton(kind, act.label(f.name), () => cur().type, (id) => act.setProp(f.name, id ? { ...cur(), type: id } : null), { only: (o) => text || !/^(typewriter|words|letters)$/.test(o) });
  live.push((l) => btn.show(read(l[0])?.type, l.some((c) => read(c)?.type !== read(l[0])?.type)));
  const type = list[0][f.name]?.type, rows = [h('div', { class: 'row' }, name(f), btn)];
  if (type && type !== 'none') {
    const len = F.number({ label: 'Length', unit: ' s', step: 0.05, digits: 2, min: 0.05, max: 10, oninput: (v) => act.previewProp(f.name, { ...cur(), duration: round(v, 2) }), onchange: (v) => act.setProp(f.name, { ...cur(), duration: round(v, 2) }), oncancel: act.cancelProp });
    const ez = F.select({ label: 'Curve', placeholder: 'Automatic', options: [{ value: null, label: 'Automatic' }, ...F.easeOptions(S.schema.eases)], onchange: (v) => { const m = { ...cur() }; v ? (m.ease = v) : delete m.ease; act.setProp(f.name, m); } });
    live.push(([c]) => { const m = read(c); if (!m) return; len.set(m.duration ?? LENGTH[m.type] ?? 0.5, { unset: m.duration == null }); ez.set(m.ease ?? null); });
    rows.push(h('div', { class: 'row' }, h('span', { class: 'lab sub' }, 'Length, curve'), h('div', { class: 'two' }, len, ez)));
  }
  if (kind === 'transition' && type && list.length === 1) {
    const c = list[0], t = S.project.tracks.find((x) => x.clips.some((y) => y.id === c.id));
    if (!t.clips.some((x) => x.id !== c.id && Math.abs(x.start + x.duration - c.start) < 0.021)) rows.push(h('small', { class: 'fine note' }, 'Plays only when another clip on this track ends where this one starts.'));
  }
  return rows;
}

function grading() {
  return wheels([['lift', 'Shadows'], ['gamma', 'Middle'], ['gain', 'Highlights']].map(([n, label]) => ({ f: act.field(n), label })).filter((x) => x.f), live);
}

function greenScreen(f) {
  const c = bind(f, (p) => F.color({ ...p, gradient: false, placeholder: 'Off', fallback: '#00B140' })), off = iconButton('close', 'Turn off', () => act.setProp(f.name, null), { size: 14 });
  live.push((l) => { off.hidden = !l.some((x) => x[f.name]); });
  return h('div', { class: 'row' }, h('span', { class: 'lab', 'data-tip': f.doc, 'data-side': 'left' }, 'Remove'), c, off);
}

function mask(f) {
  return h('div', { class: 'row' }, name(f), bind(f, (p) => F.select({ ...p, placeholder: 'None', options: [{ value: null, label: 'None' }, ...f.options], onchange: (v) => p.onchange(v) })));
}

function lut(f) {
  const add = iconButton('upload', 'Add a .cube file', () => {
    const i = h('input', { type: 'file', accept: '.cube' });
    i.addEventListener('change', async () => { try { act.setProp('lut', (await upload(i.files[0])).src); } catch (e) { fail(e); } });
    i.click();
  }, { size: 16 });
  return h('div', { class: 'row' }, name(f), bind(f, (p) => F.text({ ...p, oninput: null, placeholder: 'None', onchange: (v) => p.onchange(v.trim() || null) })), add);
}

function filter(f) {
  const b = lookButton('filter', 'Filter', () => clips()[0]?.filter, (id) => act.setProp('filter', id));
  live.push((l) => b.show(l[0]?.filter, l.some((c) => c.filter !== l[0].filter)));
  return h('div', { class: 'row' }, name(f), b);
}

function dataTable(f) {
  const box = h('div', { class: 'data' });
  let shown = '';
  const data = () => clips()[0]?.data || [];
  const write = (i, ch) => act.setProp('data', data().map((d, n) => { if (n !== i) return d; const v = { ...d, ...ch }; if (v.color == null) delete v.color; return v; }));
  live.push(([c]) => {
    if (!c) return;
    const s = JSON.stringify(c.data);
    if (s === shown || box.contains(document.activeElement) && document.activeElement.tagName === 'INPUT') return;
    shown = s;
    fill(box, data().map((d, i) => h('div', { class: 'data-row' },
      F.color({ label: `Colour of ${d.label}`, value: d.color, fallback: '#FFFFFF', gradient: false, onchange: (v) => write(i, { color: v }) }),
      F.text({ label: 'Label', value: d.label, onchange: (v) => write(i, { label: v }) }),
      F.number({ label: `Value of ${d.label}`, value: d.value, digits: 2, onchange: (v) => write(i, { value: v }) }),
      iconButton('close', 'Remove row', () => act.setProp('data', data().filter((_, n) => n !== i)), { size: 14, class: data().length < 2 ? 'hide' : '' }))),
    button('Add row', () => act.setProp('data', [...data(), { label: 'New', value: 10 }]), { icon: 'plus', class: 'small' }));
  });
  return h('div', { class: 'row wide' }, name(f, 'Values'), box);
}

/* ---- Project, when nothing is selected --------------------------------------------------- */
const SIZES = [['Wide, 16:9', 1920, 1080], ['Tall, 9:16', 1080, 1920], ['Square, 1:1', 1080, 1080], ['Portrait, 4:5', 1080, 1350], ['Wide 4K', 3840, 2160], ['Cinema, 21:9', 2560, 1080]];
function projectPanel() {
  const set = (props, label) => edit([{ op: 'setProject', props }], label);
  const p = () => S.project;
  const nm = F.text({ label: 'Project name', placeholder: 'Untitled', onchange: (v) => set({ name: v.trim() }, 'Rename project') });
  const size = F.select({ label: 'Frame', options: SIZES.map(([label, w, hh]) => ({ value: w + 'x' + hh, label, note: `${w} × ${hh}`, art: shape(w, hh) })), onchange: (v) => { const [w, hh] = v.split('x').map(Number); set({ width: w, height: hh }, 'Change frame size'); } });
  const even = (v) => Math.max(16, Math.min(7680, Math.round(v / 2) * 2));
  const w = F.number({ label: 'Width', prefix: 'W', min: 16, max: 7680, step: 2, oninput: () => {}, onchange: (v) => set({ width: even(v) }, 'Change frame size') });
  const hh = F.number({ label: 'Height', prefix: 'H', min: 16, max: 7680, step: 2, oninput: () => {}, onchange: (v) => set({ height: even(v) }, 'Change frame size') });
  const rate = F.select({ label: 'Frame rate', options: [24, 25, 30, 50, 60].map((n) => ({ value: n, label: `${n} per second` })), onchange: (v) => set({ fps: v }, 'Change frame rate') });
  const bg = F.color({ label: 'Background', onchange: (v) => set({ background: v }, 'Change background') });
  const len = F.number({ label: 'Fixed length', unit: ' s', digits: 2, step: 0.1, min: 0.1, max: 86400, placeholder: 'Ends with the last clip', oninput: () => {}, onchange: (v) => set({ duration: v }, 'Set project length') });
  const auto = iconButton('reset', 'End with the last clip', () => set({ duration: null }, 'Set project length'), { size: 14 });
  const facts = h('p', { class: 'fine' });
  live.push(() => {
    nm.set(p().name); size.set(p().width + 'x' + p().height); w.set(p().width); hh.set(p().height); rate.set(p().fps); bg.set(p().background || '#000000');
    if (!SIZES.some((s) => s[1] === p().width && s[2] === p().height)) size.querySelector('.sel-label').textContent = 'Custom';
    len.set(p().duration ?? null, { unset: p().duration == null }); auto.hidden = p().duration == null;
    facts.textContent = `${timecode(S.length, fps())} long, ${plural(p().tracks.reduce((n, t) => n + t.clips.length, 0), 'clip')} on ${plural(p().tracks.length, 'track')}. Select a clip to change it.`;
  });
  const row = (l, ...c) => h('div', { class: 'row' }, h('span', { class: 'lab' }, l), c);
  return [
    h('header', { class: 'insp-head' }, h('h2', { class: 'insp-name' }, 'Project')),
    h('div', { class: 'grp-rows first' }, row('Name', nm), row('Frame', size), row('Size', h('div', { class: 'two' }, w, hh)), row('Frame rate', rate), row('Background', bg), row('Length', len, auto), facts),
  ];
}
const shape = (w, hh) => h('span', { class: 'ratio', style: { width: Math.round(14 * Math.min(1, w / hh)) + 'px', height: Math.round(14 * Math.min(1, hh / w)) + 'px' } });
