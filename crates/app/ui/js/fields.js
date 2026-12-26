// Form controls. Each returns an element with `set(value, {unset, mixed})`.
import { ease } from './ease.js';
import { closePopover, menu, popover } from './float.js';
import { clamp, h, icon, iconButton, round, svg, title, track } from './util.js';

/** Plain arithmetic such as "1920/2" or "+=10" in number fields. */
function calc(text, now) {
  let s = text.replace(',', '.').trim();
  const rel = /^([+\-*/])=(.*)$/.exec(s);
  if (rel) s = `${now}${rel[1]}${rel[2]}`;
  const tokens = s.match(/\d*\.?\d+(?:e[+-]?\d+)?|[-+*/()]/gi);
  if (!tokens || tokens.join('') !== s.replace(/\s/g, '')) return NaN;
  let i = 0;
  const atom = () => {
    const t = tokens[i++];
    if (t === '-') return -atom();
    if (t === '+') return atom();
    if (t === '(') { const v = sum(); i++; return v; }
    return Number(t);
  };
  const product = () => { let v = atom(); while (tokens[i] === '*' || tokens[i] === '/') v = tokens[i++] === '*' ? v * atom() : v / atom(); return v; };
  const sum = () => { let v = product(); while (tokens[i] === '+' || tokens[i] === '-') v = tokens[i++] === '+' ? v + product() : v - product(); return v; };
  const v = sum();
  return i >= tokens.length && Number.isFinite(v) ? v : NaN;
}

/**
 * A number you can type or drag. `unit: 'len'` also accepts percentages.
 * oninput fires while dragging, onchange once when done, oncancel on Escape.
 */
export function number(o) {
  let value = o.value, percent = false, dragging = false;
  const step = o.step || 1, digits = o.digits ?? (step < 0.1 ? 2 : step < 1 ? 1 : 0);
  const len = o.unit === 'len', suffix = len ? '' : o.unit || '';
  const show = (v) => {
    if (v == null || Number.isNaN(v)) return '';
    return round(v * (o.times || 1), percent ? 1 : digits) + (percent ? '%' : suffix);
  };
  const input = h('input', { class: 'num', type: 'text', inputmode: 'decimal', autocomplete: 'off', spellcheck: 'false', 'aria-label': o.label, disabled: o.disabled });
  const el = h('div', { class: 'field num-field' + (o.prefix ? ' has-prefix' : '') }, o.prefix && h('span', { class: 'prefix', 'aria-hidden': 'true' }, o.prefix), input);
  const read = (v) => { percent = len && typeof v === 'string' && v.trim().endsWith('%'); return typeof v === 'string' ? parseFloat(v) : v; };
  const out = (v) => { v = round(v, 4); return percent ? v + '%' : v; };
  const limit = (v) => (len ? v : clamp(v, o.min ?? -Infinity, o.max ?? Infinity));

  el.set = (v, s = {}) => {
    if (dragging) return;
    value = read(v);
    el.classList.toggle('unset', !!s.unset);
    input.placeholder = s.mixed ? 'Mixed' : o.placeholder || '';
    if (document.activeElement !== input || !input.dataset.editing) input.value = s.mixed ? '' : show(value);
  };
  el.set(o.value, { unset: o.unset, mixed: o.mixed });

  const send = (v, done) => { value = v; input.value = show(v); (done ? o.onchange : o.oninput || (() => {}))(out(v)); };
  const typed = () => {
    delete input.dataset.editing;
    let s = input.value.trim();
    if (s === show(value) || s === '') { input.value = show(value); return; }
    if (len) percent = s.endsWith('%');
    s = s.replace(/%$|px$/, '');
    if (suffix && s.endsWith(suffix.trim())) s = s.slice(0, -suffix.trim().length);
    const v = calc(s, value * (o.times || 1)) / (o.times || 1);
    if (Number.isNaN(v)) { input.value = show(value); return; }
    send(limit(v), true);
  };

  el.addEventListener('pointerdown', (e) => {
    if (e.button || o.disabled || document.activeElement === input) return;
    e.preventDefault();
    let x = e.clientX, moved = false, v = value ?? o.fallback ?? 0;
    const from = value;
    track(e, {
      on: el,
      move: (ev) => {
        if (!moved && Math.abs(ev.clientX - e.clientX) < 3) return;
        if (!moved) { moved = dragging = true; document.body.classList.add('scrubbing'); }
        const speed = (ev.shiftKey ? 10 : ev.altKey ? 0.1 : 1) * (percent ? 0.1 : step);
        v = limit(v + (ev.clientX - x) * speed);
        x = ev.clientX;
        send(v, false);
      },
      up: () => {
        dragging = false;
        document.body.classList.remove('scrubbing');
        if (moved) send(v, true);
        else { input.focus(); input.select(); }
      },
      cancel: () => { dragging = false; document.body.classList.remove('scrubbing'); value = from; input.value = show(from); o.oncancel?.(); },
    });
  });
  input.addEventListener('focus', () => { input.dataset.editing = '1'; });
  input.addEventListener('blur', typed);
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') { typed(); input.dataset.editing = '1'; input.select(); }
    else if (e.key === 'Escape') { input.value = show(value); input.blur(); }
    else if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      send(limit((value ?? o.fallback ?? 0) + (e.key === 'ArrowUp' ? 1 : -1) * (e.shiftKey ? 10 : e.altKey ? 0.1 : 1) * (percent ? 1 : step)), true);
    }
    e.stopPropagation();
  });
  return el;
}

export function text(o) {
  const el = h(o.lines ? 'textarea' : 'input', {
    class: 'field txt', rows: o.lines, type: o.lines ? null : o.type || 'text', placeholder: o.placeholder, 'aria-label': o.label,
    spellcheck: o.lines ? 'true' : 'false', autocomplete: 'off', value: o.value ?? '',
  });
  let last = el.value;
  el.set = (v, s = {}) => { if (document.activeElement !== el) { el.value = last = v ?? ''; el.placeholder = s.mixed ? 'Mixed' : o.placeholder || ''; } };
  el.addEventListener('input', () => o.oninput?.(el.value));
  el.addEventListener('blur', () => { if (el.value !== last) { last = el.value; o.onchange?.(last); } });
  el.addEventListener('keydown', (e) => {
    e.stopPropagation();
    if (e.key === 'Enter' && (!o.lines || e.ctrlKey)) { e.preventDefault(); el.blur(); o.onenter?.(el.value); }
    if (e.key === 'Escape') { el.value = last; o.oninput?.(last); el.blur(); }
  });
  return el;
}

/** options: [{value, label, note?, art?, style?}] or plain strings. */
export function select(o) {
  const opts = o.options.map((x) => (typeof x === 'object' ? x : { value: x, label: title(x) }));
  const label = h('span', { class: 'sel-label' });
  const el = h('button', {
    type: 'button', class: 'field sel', 'aria-haspopup': 'menu', disabled: o.disabled,
    onclick: () => menu(opts.map((x) => x === '-' || x.head ? x : ({ ...x, checked: x.value === el.value2, run: () => { el.set(x.value); o.onchange(x.value); } })), el, { width: el.offsetWidth }),
  }, label, icon('down', 14));
  el.set = (v, s = {}) => {
    el.value2 = v;
    const hit = opts.find((x) => x.value === v);
    label.textContent = s.mixed ? 'Mixed' : hit?.label ?? (v == null || v === '' ? o.placeholder || 'Default' : String(v));
    el.classList.toggle('unset', !!s.unset || v == null);
    el.setAttribute('aria-label', `${o.label}: ${label.textContent}`);
  };
  el.set(o.value, { unset: o.unset });
  return el;
}

/** options: [{value, label, icon?}] */
export function segments(o) {
  const el = h('div', { class: 'seg', role: 'radiogroup', 'aria-label': o.label }, o.options.map((x) => h('button', {
    type: 'button', role: 'radio', 'data-tip': x.icon ? x.label : x.tip, 'aria-label': x.icon ? x.label : null,
    onclick: () => { el.set(x.value); o.onchange(x.value); },
  }, x.icon ? icon(x.icon, 16) : x.label)));
  el.set = (v) => o.options.forEach((x, i) => {
    const on = x.value === v;
    el.children[i].setAttribute('aria-checked', String(on));
    el.children[i].tabIndex = on || (i === 0 && !o.options.some((y) => y.value === v)) ? 0 : -1;
  });
  el.set(o.value);
  el.addEventListener('keydown', (e) => {
    const d = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (!d) return;
    e.preventDefault(); e.stopPropagation();
    const kids = [...el.children], n = kids[(kids.indexOf(document.activeElement) + d + kids.length) % kids.length];
    n.focus(); n.click();
  });
  return el;
}

export function toggle(o) {
  const el = h('button', { type: 'button', class: 'switch', role: 'switch', 'aria-label': o.label, onclick: () => { const v = el.getAttribute('aria-checked') !== 'true'; el.set(v); o.onchange(v); } }, h('span'));
  el.set = (v) => el.setAttribute('aria-checked', String(!!v));
  el.set(o.value);
  return el;
}

export function slider(o) {
  const el = h('input', { type: 'range', class: 'slider', min: o.min, max: o.max, step: o.step || 'any', 'aria-label': o.label, 'data-tip': o.tip, value: o.value });
  // Around zero the line grows from the middle.
  const pos = (v) => ((v - o.min) / (o.max - o.min)) * 100, zero = o.min < 0 && o.max > 0 ? pos(0) : 0;
  const paint = () => { const p = pos(el.value); el.style.setProperty('--from', Math.min(p, zero) + '%'); el.style.setProperty('--at', Math.max(p, zero) + '%'); };
  el.set = (v) => { el.value = v; paint(); };
  el.addEventListener('input', () => { paint(); o.oninput(+el.value); });
  el.addEventListener('change', () => o.onchange?.(+el.value));
  paint();
  return el;
}

/* ---- Colour --------------------------------------------------------------------- */
const probe = document.createElement('canvas').getContext('2d');
/** Any CSS colour as [r, g, b, a] with a in 0..1. */
export function rgba(s) {
  const m = /^#([0-9a-f]{6})([0-9a-f]{2})?$/i.exec(s || '');
  if (m) return [0, 2, 4].map((i) => parseInt(m[1].slice(i, i + 2), 16)).concat(m[2] ? parseInt(m[2], 16) / 255 : 1);
  probe.fillStyle = '#000'; probe.fillStyle = s || '#000';
  const v = probe.fillStyle;
  if (v[0] === '#') return rgba(v);
  const n = v.match(/[\d.]+/g).map(Number);
  return [n[0], n[1], n[2], n[3] ?? 1];
}
const hex2 = (n) => Math.round(clamp(n, 0, 255)).toString(16).padStart(2, '0').toUpperCase();
export const toHex = ([r, g, b, a = 1]) => '#' + hex2(r) + hex2(g) + hex2(b) + (a < 0.998 ? hex2(a * 255) : '');
function toHsv([r, g, b]) {
  const mx = Math.max(r, g, b), d = mx - Math.min(r, g, b);
  const hue = !d ? 0 : mx === r ? ((g - b) / d + 6) % 6 : mx === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [hue * 60, mx ? d / mx : 0, mx / 255];
}
function fromHsv([hue, s, v]) {
  const f = (n) => { const k = (n + hue / 60) % 6; return 255 * (v - v * s * Math.max(0, Math.min(k, 4 - k, 1))); };
  return [f(5), f(3), f(1)];
}

export function parsePaint(s) {
  const m = /^linear\((.*)\)$/.exec(s || '');
  if (!m) return { stops: [s || '#FFFFFF'] };
  const parts = m[1].split(',').map((x) => x.trim());
  return { angle: parseFloat(parts[0]) || 0, stops: parts.slice(1) };
}
const paintText = (p) => (p.angle == null ? p.stops[0] : `linear(${round(p.angle, 1)}, ${p.stops.join(', ')})`);
export const cssPaint = (s) => { const p = parsePaint(s); return p.angle == null ? p.stops[0] : `linear-gradient(${p.angle}deg, ${p.stops.join(', ')})`; };

export let swatches = () => [];
export const setSwatches = (fn) => { swatches = fn; };

function picker(o) {
  const paint = parsePaint(o.value);
  let at = 0, alpha = 1, hsv = [0, 0, 1];
  const load = () => { const c = rgba(paint.stops[at]); alpha = c[3]; const n = toHsv(c); hsv = [n[1] && n[2] ? n[0] : hsv[0], n[1], n[2]]; };
  load();

  const area = h('div', { class: 'cp-area', tabindex: 0, role: 'slider', 'aria-label': 'Saturation and brightness', 'data-focus': true }, h('i'));
  const hue = h('input', { type: 'range', class: 'cp-hue', min: 0, max: 360, 'aria-label': 'Hue' });
  const al = h('input', { type: 'range', class: 'cp-alpha', min: 0, max: 100, 'aria-label': 'Opacity' });
  const hexIn = h('input', { class: 'field', type: 'text', 'aria-label': 'Hex colour', spellcheck: 'false' });
  const pct = h('span', { class: 'cp-pct' });
  const stops = h('div', { class: 'cp-stops' });
  const angle = number({ label: 'Gradient angle', value: paint.angle ?? 90, unit: '°', min: -360, max: 360, oninput: (v) => { paint.angle = v; push(false); }, onchange: (v) => { paint.angle = v; push(true); } });
  const mode = segments({ label: 'Fill type', value: paint.angle == null ? 'solid' : 'linear', options: [{ value: 'solid', label: 'Solid' }, { value: 'linear', label: 'Gradient' }], onchange: (v) => {
    if (v === 'solid') { paint.stops = [paint.stops[at]]; delete paint.angle; at = 0; }
    else { paint.angle = 90; paint.stops = [paint.stops[0], toHex([...fromHsv([(hsv[0] + 20) % 360, hsv[1], hsv[2] * 0.6]), 1])]; }
    draw(); push(true);
  } });

  const push = (done) => (done ? o.onchange : o.oninput)(paintText(paint));
  const change = (done) => { paint.stops[at] = toHex([...fromHsv(hsv), alpha]); draw(); push(done); };
  function draw() {
    const solid = `rgb(${fromHsv(hsv).map(Math.round)})`;
    area.style.setProperty('--hue', `hsl(${hsv[0]} 100% 50%)`);
    area.firstChild.style.transform = `translate(${hsv[1] * 232}px, ${(1 - hsv[2]) * 136}px)`;
    area.firstChild.style.background = solid;
    area.setAttribute('aria-valuetext', `Saturation ${Math.round(hsv[1] * 100)}%, brightness ${Math.round(hsv[2] * 100)}%`);
    area.setAttribute('aria-valuenow', Math.round(hsv[2] * 100));
    hue.value = hsv[0]; al.value = alpha * 100;
    al.style.setProperty('--c', solid);
    pct.textContent = Math.round(alpha * 100) + '%';
    if (document.activeElement !== hexIn) hexIn.value = paint.stops[at].toUpperCase();
    const grad = paint.angle != null;
    stops.hidden = !grad; angle.parentNode && (angle.hidden = !grad);
    if (grad) stops.replaceChildren(...paint.stops.map((c, i) => h('button', { type: 'button', class: 'swatch', 'aria-label': `Colour ${i + 1}`, 'aria-pressed': String(i === at), onclick: () => { at = i; load(); draw(); } }, h('i', { style: { background: c } }))));
  }
  area.addEventListener('pointerdown', (e) => {
    const r = area.getBoundingClientRect();
    const to = (ev, done) => { hsv[1] = clamp((ev.clientX - r.left) / r.width, 0, 1); hsv[2] = 1 - clamp((ev.clientY - r.top) / r.height, 0, 1); change(done); };
    to(e, false);
    track(e, { move: (ev) => to(ev, false), up: (ev) => ev && to(ev, true) });
  });
  area.addEventListener('keydown', (e) => {
    const d = { ArrowRight: [1, 0.02], ArrowLeft: [1, -0.02], ArrowUp: [2, 0.02], ArrowDown: [2, -0.02] }[e.key];
    if (d) { e.preventDefault(); e.stopPropagation(); hsv[d[0]] = clamp(hsv[d[0]] + d[1], 0, 1); change(true); }
  });
  for (const [el, fn] of [[hue, () => { hsv[0] = +hue.value % 360; }], [al, () => { alpha = al.value / 100; }]]) {
    el.addEventListener('input', () => { fn(); change(false); });
    el.addEventListener('change', () => { fn(); change(true); });
  }
  hexIn.addEventListener('keydown', (e) => { e.stopPropagation(); if (e.key === 'Enter') hexIn.blur(); if (e.key === 'Escape') closePopover(); });
  hexIn.addEventListener('blur', () => {
    let s = hexIn.value.trim();
    if (/^[0-9a-f]{3}([0-9a-f]{3}([0-9a-f]{2})?)?$/i.test(s)) s = '#' + s;
    if (!CSS.supports('color', s)) return draw();
    const next = toHex(rgba(s));
    if (next === paint.stops[at].toUpperCase()) return;
    paint.stops[at] = next; load(); draw(); push(true);
  });
  const pick = window.EyeDropper && iconButton('dropper', 'Pick a colour from the screen', async () => {
    try { const r = await new EyeDropper().open(); paint.stops[at] = toHex(rgba(r.sRGBHex)); load(); draw(); push(true); } catch {}
  });
  const used = [...new Set(['#FFFFFF', '#000000', ...swatches()])].slice(0, 16);
  const el = h('div', { class: 'cp' }, o.gradient !== false && mode, area, h('div', { class: 'cp-row' }, hue), h('div', { class: 'cp-row' }, al),
    h('div', { class: 'cp-row' }, hexIn, pct, pick), h('div', { class: 'cp-row' }, stops, angle),
    h('div', { class: 'cp-sw', role: 'group', 'aria-label': 'Colours in this project' }, used.map((c) => h('button', { type: 'button', class: 'swatch', 'aria-label': c, 'data-tip': c, onclick: () => { paint.stops[at] = c; load(); draw(); push(true); } }, h('i', { style: { background: c } })))));
  draw();
  return el;
}

export function color(o) {
  const chip = h('i'), label = h('span', { class: 'sel-label' });
  const el = h('button', {
    type: 'button', class: 'field col', 'aria-haspopup': 'dialog',
    onclick: () => popover(picker({ value: el.value2 || o.fallback || '#FFFFFF', gradient: o.gradient, oninput: (v) => { show(v); o.oninput?.(v); }, onchange: (v) => { el.set(v); o.onchange(v); } }), el, { label: o.label, side: 'left', class: 'cp-pop' }),
  }, h('span', { class: 'chip' }, chip), label);
  const show = (v) => { chip.style.background = v ? cssPaint(v) : 'none'; label.textContent = v ? (v.startsWith('linear') ? 'Gradient' : v.toUpperCase()) : o.placeholder || 'None'; };
  el.set = (v, s = {}) => {
    el.value2 = v;
    show(v);
    if (s.mixed) label.textContent = 'Mixed';
    el.classList.toggle('unset', v == null || !!s.unset);
    el.setAttribute('aria-label', `${o.label}: ${label.textContent}`);
  };
  el.set(o.value, { unset: o.unset, mixed: o.mixed });
  return el;
}

/* ---- Easing ------------------------------------------------------------------------ */
export function curve(name, w = 28, hgt = 20) {
  const n = 24, lo = -0.15, span = 1.3;
  let d = '';
  for (let i = 0; i <= n; i++) d += `${i ? 'L' : 'M'}${((i / n) * (w - 4) + 2).toFixed(1)} ${(hgt - 2 - ((ease(name, i / n) - lo) / span) * (hgt - 4)).toFixed(1)}`;
  return svg('svg', { viewBox: `0 0 ${w} ${hgt}`, width: w, height: hgt, class: 'i', 'aria-hidden': 'true' }, svg('path', { d }));
}
const EASE_NAMES = {
  linear: 'Even', hold: 'Hold, then jump', in: 'Speeds up', out: 'Slows down', inOut: 'Smooth', inQuart: 'Speeds up, strong', outQuart: 'Slows down, strong',
  inOutQuart: 'Smooth, strong', inExpo: 'Speeds up, sharp', outExpo: 'Slows down, sharp', inOutExpo: 'Smooth, sharp', inBack: 'Pulls back first', outBack: 'Overshoots', spring: 'Spring', bounce: 'Bounce',
};
export const easeOptions = (names) => names.map((e) => ({ value: e, label: EASE_NAMES[e] || e, art: curve(e, 20, 16) }));
