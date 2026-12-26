// Colour wheels and the tone curve.
import * as act from './actions.js';
import { rgba, slider, toHex } from './fields.js';
import { only } from './store.js';
import { clamp, h, iconButton, round, svg, track } from './util.js';

const PHASE = [0, (2 * Math.PI) / 3, (4 * Math.PI) / 3], REACH = 110;
const hex = (level, x, y) => toHex([...PHASE.map((p) => clamp(Math.round(level + REACH * (x * Math.cos(p) + y * Math.sin(p))), 0, 255)), 1]);
/** A wheel's colour as lightness plus a push towards a hue. */
function read(v) {
  const c = rgba(v || '#808080'), level = (c[0] + c[1] + c[2]) / 3;
  const part = (fn) => (PHASE.reduce((n, p, i) => n + c[i] * fn(p), 0) * 2) / 3 / REACH;
  return [level, part(Math.cos), part(Math.sin)];
}

/** Shadows, middle tones and highlights, side by side. */
export function wheels(fields, live) {
  return h('div', { class: 'wheels' }, fields.map(({ f, label }) => {
    let now = [128, 0, 0];
    const send = (fn) => fn(f.name, round(now[0]) === 128 && !now[1] && !now[2] ? null : hex(...now));
    const puck = h('i'), show = () => { puck.style.transform = `translate(${now[1] * 32}px, ${now[2] * 32}px)`; level.set(now[0] - 128); disc.setAttribute('aria-valuetext', hex(...now)); };
    const set = (x, y) => { const d = Math.hypot(x, y), k = d > 1 ? 1 / d : 1; now = [now[0], d < 0.04 ? 0 : x * k, d < 0.04 ? 0 : y * k]; show(); };
    const disc = h('div', { class: 'wheel', role: 'slider', tabindex: 0, 'aria-label': `${label} colour`, 'aria-valuenow': 0, 'data-tip': 'Drag to colour. Double-click to reset',
      onpointerdown: (e) => { const from = now.slice(), at = [e.clientX, e.clientY]; track(e, { move: (ev) => { const slow = ev.shiftKey ? 0.25 : 1; set(from[1] + ((ev.clientX - at[0]) / 32) * slow, from[2] + ((ev.clientY - at[1]) / 32) * slow); send(act.previewProp); }, up: () => { if (now[1] !== from[1] || now[2] !== from[2]) send(act.setProp); }, cancel: () => { now = from; show(); act.cancelProp(); } }); },
      onkeydown: (e) => { const d = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key]; if (!d) return; e.preventDefault(); e.stopPropagation(); set(now[1] + d[0] * 0.05, now[2] + d[1] * 0.05); send(act.setProp); },
      ondblclick: () => act.setProp(f.name, null) }, puck);
    const lit = (fn) => (v) => { now[0] = v + 128; send(fn); };
    const level = slider({ label: `${label} lightness`, min: -128, max: 127, value: 0, oninput: lit(act.previewProp), onchange: lit(act.setProp) });
    level.addEventListener('dblclick', () => act.setProp(f.name, null));
    live.push(([c]) => { if (c) { now = read(c[f.name]); show(); } });
    return h('div', null, disc, level, h('span', { class: 'fine' }, label));
  }));
}

const W = 240, H = 130, MAX = 16;
const parse = (s) => (s || '0,0 1,1').split(/\s+/).map((p) => p.split(',').map(Number));
export function toneCurve(live) {
  let pts = parse();
  const line = svg('path', { class: 'tc-line' }), dots = svg('g'), px = ([x, y]) => [x * W, (1 - y) * H];
  const el = svg('svg', { class: 'tone', viewBox: `-6 -6 ${W + 12} ${H + 12}`, role: 'group', 'aria-label': 'Tone curve' },
    svg('path', { class: 'tc-grid', d: `M0 0h${W}v${H}H0zM${W / 4} 0v${H}M${W / 2} 0v${H}M${(W * 3) / 4} 0v${H}M0 ${H / 2}h${W}M0 ${H}L${W} 0` }), line, dots);
  const plain = () => pts.length === 2 && pts[0].join() === '0,0' && pts[1].join() === '1,1';
  const send = (fn) => fn('curve', plain() ? null : pts.map((p) => p.map((v) => round(v, 3)).join()).join(' '));
  function show() {
    line.setAttribute('d', 'M' + pts.map((p) => px(p).join(' ')).join('L'));
    while (dots.children.length > pts.length) dots.lastChild.remove();
    pts.forEach((p, i) => {
      const d = dots.children[i] || dots.appendChild(svg('circle', { r: 5, tabindex: 0, role: 'slider', 'aria-valuemin': 0, 'aria-valuemax': 100 }));
      const [x, y] = px(p);
      d.setAttribute('cx', x); d.setAttribute('cy', y);
      d.setAttribute('aria-valuenow', Math.round(p[1] * 100)); d.setAttribute('aria-label', `Input ${Math.round(p[0] * 100)}, output`);
    });
  }
  const move = (i, x, y) => { const lo = i ? pts[i - 1][0] + 0.01 : 0, hi = i < pts.length - 1 ? pts[i + 1][0] - 0.01 : 1; pts[i] = [clamp(x, lo, hi), clamp(y, 0, 1)]; show(); };
  const at = (e) => { const r = el.getBoundingClientRect(), k = (W + 12) / r.width; return [((e.clientX - r.left) * k - 6) / W, 1 - ((e.clientY - r.top) * k - 6) / H]; };
  const drop = (i) => { if (i > 0 && i < pts.length - 1) { pts.splice(i, 1); show(); send(act.setProp); } };
  el.addEventListener('pointerdown', (e) => {
    if (e.button || !only()) return;
    let i = [...dots.children].indexOf(e.target);
    const [x, y] = at(e), fresh = i < 0;
    if (fresh) {
      if (pts.length >= MAX) return;
      i = pts.findIndex((p) => p[0] > x + 0.01);
      if (i < 1) return;
      pts.splice(i, 0, [x, y]); show();
    }
    let moved = fresh;
    track(e, { on: el, move: (ev) => { moved = true; move(i, ...at(ev)); send(act.previewProp); }, up: () => moved && send(act.setProp), cancel: act.cancelProp });
    dots.children[i].focus();
  });
  el.addEventListener('dblclick', (e) => drop([...dots.children].indexOf(e.target)));
  el.addEventListener('keydown', (e) => {
    const i = [...dots.children].indexOf(e.target), d = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] }[e.key];
    if (i < 0 || (!d && e.key !== 'Delete')) return;
    e.preventDefault(); e.stopPropagation();
    if (!d) return drop(i);
    move(i, pts[i][0] + d[0] * 0.02, pts[i][1] + d[1] * 0.02); send(act.setProp);
  });
  live.push(([c]) => { if (c) { pts = parse(c.curve); show(); } });
  return h('div', { class: 'tone-box' }, el, h('div', { class: 'tone-foot' }, h('span', { class: 'fine' }, 'Click to add a point. Double-click one to remove it.'), iconButton('reset', 'Straighten the curve', () => act.setProp('curve', null), { size: 14 })));
}
