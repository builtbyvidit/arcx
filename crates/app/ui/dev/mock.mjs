// Stand-in for the ArcX server, for working on the editor. Standard library only.
//   node crates/app/ui/dev/mock.mjs [port]      then open http://127.0.0.1:4173
// ARCX_MOCK_SLOW=1 makes frames slow, to see how playback copes.
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { sample, px } from '../js/ease.js';
import { apply, end, length } from '../js/ops.js';
import { Img, color, ellipse, fill, font, glyphs, measure, png, rect, spin } from './raster.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url)), UI = path.join(HERE, '..');
const PORT = +(process.argv[2] || process.env.PORT || 4173), TOKEN = 'mock-token';
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

/* ---- Schema, read from the Rust source so it cannot drift ------------------------ */
const src = fs.readFileSync(path.join(UI, '../../core/src/project.rs'), 'utf8');
const list = (s) => [...s.matchAll(/"([^"]+)"/g)].map((m) => m[1]);
const consts = Object.fromEntries([...src.matchAll(/const (\w+): &\[&str\] =\s*&?\[?([^;]*);/g)].map((m) => [m[1], m[2].includes('"') ? list(m[2]) : m[2].trim()]));
const KINDS = consts.KINDS;
const extra = (n) => [...(consts.CAMERA.includes(n) ? ['camera'] : []), ...(consts.ADJUST.includes(n) ? ['adjust'] : [])];
const on = (s) => (s.startsWith('&') ? list(s) : s === 'ALL' ? KINDS : consts[s] === '' || s === 'PIC' ? [] : consts[s]);
const FIELDS = [...src.matchAll(/^    f\("(\w+)", Ty::(\w+)(?:\((.*?)\))?, (\w+|&\[[^\]]*\]), (true|false), "((?:[^"\\]|\\.)*)"\),$/gm)].map(([, name, ty, arg, o, animates, doc]) => {
  const f = { name, type: { Num: 'number', Len: 'length', Str: 'string', Bool: 'bool', Paint: 'paint', One: 'option', Move: 'move', Shadow: 'shadow', Effects: 'effects', Curve: 'curve', Words: 'words', Data: 'data' }[ty], on: on(o) === KINDS ? KINDS : [...(on(o).length ? on(o) : KINDS.filter((k) => !/audio|camera|adjust/.test(k))), ...extra(name)], animates: animates === 'true', doc: doc.replace(/\\"/g, '"').replace(/\\\\/g, '\\') };
  if (ty === 'Num') [f.min, f.max] = arg.split(',').map(Number);
  if (ty === 'One' || ty === 'Move') f.options = arg.startsWith('&') ? list(arg) : consts[arg];
  return f;
});
const look = fs.readFileSync(path.join(UI, '../../core/src/look.rs'), 'utf8');
const FX = [...look.matchAll(/^    e\("(\w+)", "([^"]+)", "([^"]+)", "([^"]*)"/gm)].map(([, id, name, about, ink]) => ({ id, name, about, color: !!ink }));
const FILTERS = [...look.matchAll(/^    g\("(\w+)", "([^"]+)", "([^"]+)", ([\d.]+), ([\d.]+), ([\d.]+), \[([^\]]+)\], \[([^\]]+)\]/gm)].map(([, id, name, about, con, sat, , , lights]) => ({ id, name, about, g: [+sat, +con, +lights.split(',')[0] * 200] }));
const STYLES = [
  ['duet', 'Duet', 'Small lead-in, large key words in colour, set tight', '#F0A868', 600], ['clean', 'Clean', 'Quiet subtitles for interviews and lessons', '#FFFFFF', 600], ['sweep', 'Sweep', 'Colour runs through the line in time with the voice', '#5CE1C2', 700],
  ['punch', 'Punch', 'Heavy capitals, current word jumps in colour', '#FFD60A', 900], ['block', 'Block', 'A solid box glides from word to word', '#E5383B', 800], ['solo', 'Solo', 'One word at a time, as large as it can be', '#FF4D2E', 900],
  ['editorial', 'Editorial', 'Serif sentences with italic key words', '#F2C879', 400], ['marker', 'Marker', 'A highlighter stroke under each spoken word', '#FFE14D', 700], ['terminal', 'Terminal', 'Typed monospace with a cursor, for code and tech', '#4ADE80', 400], ['bulletin', 'Bulletin', 'News-style bar with the current word lit', '#FFC93C', 600],
];
const schema = {
  kinds: KINDS, fields: FIELDS, moves: consts.MOVES, transitions: consts.TRANSITIONS, effects: FX, filters: FILTERS.map(({ g, ...f }) => f), merge: true,
  eases: ['linear', 'hold', 'in', 'out', 'inOut', 'inQuart', 'outQuart', 'inOutQuart', 'inExpo', 'outExpo', 'inOutExpo', 'inBack', 'outBack', 'spring', 'bounce'],
  captionStyles: STYLES.map(([id, name, about]) => ({ id, name, about })), fonts: ['Segoe UI', 'Bahnschrift', 'Consolas', 'Georgia', 'Impact', 'Palatino Linotype', 'Trebuchet MS', 'Verdana'],
};

const PALETTES = [['paper', 'Paper', '#FFFFFF #F2C879'], ['ember', 'Ember', '#FFF4E8 #FF6B35 #3B0D11'], ['mint', 'Mint', '#EFFFF8 #5CE1C2 #0B3D35'], ['signal', 'Signal', '#FFFFFF #FFD60A #111111'], ['cherry', 'Cherry', '#FFFFFF #E5383B #2B0A0B'], ['ice', 'Ice', '#F4FAFF #7CC6FE #0D1B2A'], ['moss', 'Moss', '#F5F7E8 #A3B565 #263018'], ['ink', 'Ink', '#111315 #F2F0EA'], ['peach', 'Peach', '#FFF6F0 #FFB38A #4A2618'], ['lime', 'Lime', '#FFFFFF #C6F135 #1C2400'], ['rust', 'Rust', '#FBEFE6 #C8553D #2D1A14'], ['steel', 'Steel', '#F3F5F7 #9FB1C1 #20272E'], ['plum', 'Plum', '#FFF3FA #C46BAE #2C1027']].map(([id, name, c]) => ({ id, name, colors: c.split(' ') }));
const FACES = [['plain', 'Plain', 'Segoe UI'], ['poster', 'Poster', 'Impact'], ['serif', 'Serif', 'Georgia'], ['mono', 'Typewriter', 'Consolas'], ['narrow', 'Narrow', 'Bahnschrift'], ['humanist', 'Humanist', 'Trebuchet MS']].map(([id, name, font]) => ({ id, name, font }));
const looks = { bases: STYLES.map(([id, name, about]) => ({ id, name, about })), palettes: PALETTES, faces: FACES, looks: STYLES.flatMap(([base, name]) => PALETTES.flatMap((p) => FACES.map((f) => ({ id: `${base}.${p.id}.${f.id}`, name: `${name}, ${p.name.toLowerCase()}, ${f.name.toLowerCase()}`, base, palette: p.id, face: f.id })))) };
/** The row captionLine needs, for a look or a plain design. */
function styleRow(id) {
  const [b, p, f] = String(id || 'clean').split('.'), s = [...(STYLES.find((x) => x[0] === b) || STYLES[1])], pal = PALETTES.find((x) => x.id === p);
  if (pal) s[3] = pal.colors[1]; s[5] = FACES.find((x) => x.id === f)?.font; return s;
}

/* ---- Sample project ----------------------------------------------------------------- */
const SPEECH = 'My grandfather built his first boat in this shed. He was *nineteen* years old. The tools are mostly the same, and so is the cold. | People ask why we still do it by hand. A hull has to *flex* with the water, and you only learn that by touching it. | Every winter we finish *one* boat. Just one. In spring we carry her down to the harbour, and the whole village comes to watch.';
function words() {
  const out = []; let t = 0.4;
  for (const w of SPEECH.split(' ')) { if (w === '|') { t += 1.1; continue; } const d = 0.12 + w.replace(/\W/g, '').length * 0.045; out.push({ t: +t.toFixed(3), d: +d.toFixed(3), w }); t += d + (/[.]/.test(w) ? 0.55 : /,/.test(w) ? 0.25 : 0.055); }
  return out;
}
const WORDS = words(), TALK = +(WORDS.at(-1).t + WORDS.at(-1).d + 0.6).toFixed(2);
const media = [
  { src: 'media/harbour-dawn.mp4', kind: 'video', duration: 24, width: 1920, height: 1080, bytes: 48200000 }, { src: 'media/shed-interior.mp4', kind: 'video', duration: 38.4, width: 1920, height: 1080, bytes: 91000000 },
  { src: 'media/anna-interview.mp4', kind: 'video', duration: 62, width: 1920, height: 1080, bytes: 142000000 }, { src: 'media/village-dusk.mp4', kind: 'video', duration: 18, width: 1920, height: 1080, bytes: 33000000 },
  { src: 'media/hull-drawing.png', kind: 'image', duration: 0, width: 2400, height: 1600, bytes: 4100000 }, { src: 'media/first-launch-1961.jpg', kind: 'image', duration: 0, width: 1800, height: 1200, bytes: 1900000, credit: { title: 'Boat launch, Ålesund 1961', author: 'Nils Vik', license: 'CC BY 4.0', licenseUrl: 'https://creativecommons.org/licenses/by/4.0/', source: 'Wikimedia Commons', page: 'https://commons.wikimedia.org/wiki/Main_Page' } },
  { src: 'media/voiceover-anna.wav', kind: 'audio', duration: TALK, bytes: 6200000 }, { src: 'media/slow-tide.wav', kind: 'audio', duration: 64, bytes: 12300000 }, { src: 'media/gulls.wav', kind: 'audio', duration: 9, bytes: 1500000 },
];
const V = (s, start, duration, o = {}) => ({ type: 'video', src: `media/${s}.mp4`, start, duration, ...o });
const seed = () => ({
  arcx: 1, name: 'The boatbuilder', width: 1920, height: 1080, fps: 30, background: '#0B0E11',
  tracks: [
    { id: 'track1', name: 'Music', clips: [{ id: 'audio1', type: 'audio', src: 'media/slow-tide.wav', start: 0, duration: TALK + 2, volume: 0.5, fadeIn: 1.5, fadeOut: 3, duck: true }] },
    { id: 'track2', name: 'Voice', clips: [{ id: 'audio2', type: 'audio', src: 'media/voiceover-anna.wav', start: 1.2, duration: TALK }] },
    { id: 'track3', name: 'Main', clips: [
      { id: 'video1', ...V('harbour-dawn', 0, 5.2, { trim: 2 }), keys: { scale: [{ t: 0, v: 1 }, { t: 5.2, v: 1.12, ease: 'linear' }] } }, { id: 'video2', ...V('shed-interior', 5.2, 6.4, { trim: 4, transition: { type: 'fade', duration: 0.8 } }) },
      { id: 'video3', ...V('anna-interview', 11.6, 8.4, { trim: 12 }) }, { id: 'video4', ...V('shed-interior', 20, 6, { trim: 20, speed: 1.5, transition: { type: 'pushLeft', duration: 0.5 } }) },
      { id: 'video5', ...V('village-dusk', 26, TALK + 3.2 - 26, { transition: { type: 'dip', duration: 1 } }) }] },
    { id: 'track4', name: 'Cutaways', clips: [{ id: 'image1', type: 'image', src: 'media/first-launch-1961.jpg', start: 7.4, duration: 2.6, w: '56%', h: '66%', x: '64%', y: '46%', rotation: -2, radius: 6, shadow: '0 12 40 #00000090', enter: { type: 'rise' }, exit: { type: 'fade' } }, { id: 'image2', type: 'image', src: 'media/hull-drawing.png', start: 16.2, duration: 3, fit: 'contain', enter: { type: 'fade' } }] },
    { id: 'track5', name: 'Graphics', clips: [
      { id: 'shape1', type: 'shape', shape: 'line', start: 1.6, duration: 3, x: '50%', y: '60%', w: 420, h: 6, fill: '#E9ECEF', enter: { type: 'wipe' }, exit: { type: 'fade' } },
      { id: 'number1', type: 'number', from: 1900, to: 1961, start: 7.8, duration: 2, x: '22%', y: '44%', size: 150, weight: 700, tracking: -0.03, exit: { type: 'fade' } },
      { id: 'chart1', type: 'chart', chart: 'column', start: 21, duration: 4, x: '74%', y: '44%', w: 700, h: 460, fill: '#FFFFFF', data: [{ label: '1970', value: 11 }, { label: '1990', value: 6 }, { label: '2010', value: 3 }, { label: 'Now', value: 1, color: '#E07A5F' }] }] },
    { id: 'track6', name: 'Titles', clips: [
      { id: 'text1', type: 'text', text: 'The boatbuilder', start: 0.8, duration: 4, size: 150, weight: 700, tracking: -0.03, y: '48%', shadow: '0 6 30 #00000080', enter: { type: 'rise', duration: 0.7 }, exit: { type: 'fade' } },
      { id: 'text2', type: 'text', text: 'Anna Lindqvist\nThird-generation builder', start: 12.2, duration: 3.4, size: 42, weight: 600, align: 'left', anchor: 'bottomLeft', x: '6%', y: '72%', background: '#101214E6', padding: 24, radius: 6, enter: { type: 'slideRight' }, exit: { type: 'fade' }, keys: { x: [{ t: 0, v: '6%' }, { t: 3.4, v: '7.5%', ease: 'linear' }], opacity: [{ t: 0, v: 0 }, { t: 0.5, v: 1 }, { t: 3, v: 1 }, { t: 3.4, v: 0 }] } },
      { id: 'text3', type: 'text', text: 'One boat every winter', start: 27.4, duration: 3.6, size: 96, weight: 700, enter: { type: 'words' } }] },
    { id: 'track7', name: 'Captions', clips: [{ id: 'captions1', type: 'captions', start: 1.2, duration: TALK, words: WORDS, style: 'duet' }] },
  ],
  credits: { 'media/first-launch-1961.jpg': media[5].credit },
});

/* ---- State --------------------------------------------------------------------------- */
let project = seed(), rev = 1, past = [], future = [], lastKey = null;
const listeners = new Set();
const send = (event, data) => { for (const r of listeners) r.write(`event: ${event}\ndata: ${JSON.stringify(data)}\n\n`); };
const state = () => ({ project, rev, path: 'D:\\Films\\boatbuilder\\project.json', length: length(project), canUndo: past.length > 0, canRedo: future.length > 0 });
class Bad extends Error { constructor(m, issues) { super(m); this.issues = issues; } }
function change(ops, label, by, merge) {
  for (const op of ops) {
    if (op.op === 'add' && !project.tracks.some((t) => t.id === op.track) && !ops.some((o) => o.op === 'addTrack')) throw new Bad(`There is no track "${op.track}".`);
    const props = { ...op.props, ...op.clip };
    for (const k in props) { const f = FIELDS.find((x) => x.name === k); if (f?.type === 'number' && props[k] != null && !(props[k] >= f.min && props[k] <= f.max)) throw new Bad('That edit was not saved.', [{ path: `${op.id || 'clip'}.${k}`, problem: `${props[k]} is not a number from ${f.min} to ${f.max}`, fix: '' }]); }
  }
  if (!merge || merge !== lastKey) { past.push(project); if (past.length > 100) past.shift(); }
  lastKey = merge || null; future = [];
  project = apply(project, ops); rev++;
  send('project', { rev, by, label });
  return state();
}
function step(from, to, label) { if (from.length) { to.push(project); project = from.pop(); rev++; lastKey = null; send('project', { rev, by: 'you', label }); } return state(); }

/* ---- Pictures ----------------------------------------------------------------------------- */
const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
const noise = (n) => { const s = Math.sin(n * 127.1) * 43758.5453; return s - Math.floor(s); };
function sky(img, stops, [x, y, w, h]) {
  for (let j = Math.max(0, y | 0); j < Math.min(img.h, y + h); j++) {
    const p = ((j - y) / h) * (stops.length - 1), i = Math.min(stops.length - 2, p | 0), c = mix(stops[i], stops[i + 1], p - i);
    const v = (255 << 24) | (c[2] << 16) | (c[1] << 8) | c[0], u = new Uint32Array(img.d.buffer);
    u.fill(v, j * img.w + Math.max(0, x | 0), j * img.w + Math.min(img.w, Math.ceil(x + w)));
  }
}
function scene(img, name, t, r, a = 1) {
  const [x, y, w, h] = r, X = (u) => x + u * w, Y = (v) => y + v * h, S = Math.min(w, h);
  const hill = (base, amp, k, sd, c) => { const p = [X(0), Y(1), X(0), Y(base)]; for (let i = 0; i <= 40; i++) p.push(X(i / 40), Y(base - amp * (0.5 + 0.5 * Math.sin(i / 40 * k + sd) * Math.cos(i / 40 * k * 0.43 + sd * 2)))); p.push(X(1), Y(1)); fill(img, [p], [...c, 1], r); };
  if (/harbour/.test(name)) {
    sky(img, [[44, 62, 84], [138, 128, 130], [232, 178, 134], [240, 205, 160]], [x, y, w, h * 0.6]);
    fill(img, ellipse(X(0.66), Y(0.5 - t * 0.004), S * 0.07, S * 0.07), [255, 236, 200, 1], r);
    hill(0.58, 0.16, 7, 1, [92, 98, 112]); hill(0.6, 0.09, 11, 3, [62, 70, 84]);
    sky(img, [[150, 138, 136], [84, 96, 112], [36, 48, 62]], [x, Y(0.6), w, h * 0.4]);
    for (let i = 0; i < 26; i++) { const v = 0.62 + (i / 26) ** 1.6 * 0.36, u = 0.66 + (noise(i) - 0.5) * 0.3 * (v - 0.4) + Math.sin(t * 1.4 + i) * 0.012, l = 0.02 + noise(i + 9) * 0.1; fill(img, rect(X(u - l / 2), Y(v), w * l, Math.max(1, h * 0.005)), [250, 214, 170, 0.5], r); }
    const bx = 0.28 + t * 0.004, by = 0.66 + Math.sin(t * 1.2) * 0.003;
    fill(img, [[X(bx - 0.09), Y(by), X(bx + 0.1), Y(by - 0.012), X(bx + 0.075), Y(by + 0.045), X(bx - 0.07), Y(by + 0.045)]], [26, 32, 40, 1], r); fill(img, rect(X(bx), Y(by - 0.24), Math.max(1.5, w * 0.003), h * 0.24), [26, 32, 40, 1], r); fill(img, [[X(bx + 0.006), Y(by - 0.23), X(bx + 0.07), Y(by - 0.03), X(bx + 0.006), Y(by - 0.03)]], [224, 214, 200, 0.92], r);
  } else if (/shed/.test(name)) {
    sky(img, [[42, 32, 26], [74, 54, 40], [38, 28, 22]], r);
    for (let i = 0; i < 9; i++) fill(img, rect(X(i / 9), Y(0), w * 0.006, h), [22, 16, 12, 0.8], r);
    fill(img, rect(X(0.62), Y(0.12), w * 0.24, h * 0.36), [236, 218, 184, 1], r); for (const u of [0.7, 0.78]) fill(img, rect(X(u), Y(0.12), w * 0.006, h * 0.36), [50, 36, 26, 1], r);
    fill(img, [[X(0.62), Y(0.48), X(0.86), Y(0.48), X(0.7), Y(1), X(0.3), Y(1)]], [250, 220, 170, 0.16], r);
    const p = [X(0.02), Y(0.62)]; for (let i = 0; i <= 20; i++) p.push(X(0.02 + i * 0.043), Y(0.62 + Math.sin(i / 20 * Math.PI) * 0.26)); fill(img, [p], [150, 104, 66, 1], r);
    for (let k = 1; k < 5; k++) { const q = []; for (let i = 0; i <= 20; i++) q.push(X(0.02 + i * 0.043), Y(0.62 + Math.sin(i / 20 * Math.PI) * 0.26 * (k / 5))); for (let i = 20; i >= 0; i--) q.push(X(0.02 + i * 0.043), Y(0.627 + Math.sin(i / 20 * Math.PI) * 0.26 * (k / 5))); fill(img, [q], [92, 60, 38, 1], r); }
    const hx = 0.42 + Math.sin(t * 2.2) * 0.05; fill(img, ellipse(X(hx), Y(0.34), S * 0.07, S * 0.085), [70, 48, 38, 1], r); fill(img, rect(X(hx - 0.06), Y(0.42), w * 0.12, h * 0.24, S * 0.05), [54, 66, 78, 1], r); fill(img, spin(rect(X(hx + 0.02), Y(0.52), w * 0.16, h * 0.05, S * 0.02), X(hx), Y(0.52), 12 + Math.sin(t * 4.4) * 8), [54, 66, 78, 1], r);
  } else if (/anna/.test(name)) {
    sky(img, [[58, 66, 70], [44, 50, 54], [30, 34, 38]], r);
    for (let i = 0; i < 10; i++) fill(img, ellipse(X(noise(i)), Y(noise(i + 3) * 0.7), S * (0.03 + noise(i + 7) * 0.05), S * (0.03 + noise(i + 7) * 0.05)), [214, 170, 118, 0.18], r);
    const cx = 0.6 + Math.sin(t * 0.7) * 0.006, cy = 0.4 + Math.sin(t * 1.1) * 0.006;
    fill(img, ellipse(X(cx), Y(cy + 0.03), S * 0.23, S * 0.28), [58, 38, 28, 1], r); fill(img, rect(X(cx) - S * 0.36, Y(0.72), S * 0.72, h * 0.5, S * 0.2), [70, 92, 106, 1], r); fill(img, rect(X(cx) - S * 0.07, Y(cy + 0.14), S * 0.14, h * 0.24), [196, 144, 114, 1], r);
    fill(img, ellipse(X(cx), Y(cy), S * 0.155, S * 0.205), [220, 170, 138, 1], r); fill(img, ellipse(X(cx), Y(cy - 0.17), S * 0.18, S * 0.1), [58, 38, 28, 1], r);
    for (const s of [-1, 1]) { fill(img, ellipse(X(cx) + s * S * 0.06, Y(cy - 0.01), S * 0.016, S * 0.011), [40, 30, 28, 1], r); fill(img, rect(X(cx) + s * S * 0.06 - S * 0.03, Y(cy - 0.055), S * 0.06, S * 0.009, 3), [58, 38, 28, 1], r); }
    fill(img, ellipse(X(cx), Y(cy + 0.105), S * 0.042, S * (0.008 + Math.abs(Math.sin(t * 9)) * 0.016)), [150, 74, 70, 1], r);
  } else if (/village/.test(name)) {
    sky(img, [[24, 30, 52], [74, 66, 96], [176, 116, 104], [70, 60, 76]], r); hill(0.62, 0.22, 5, 2, [44, 42, 62]);
    for (let i = 0; i < 16; i++) { const u = i / 16, ww = 0.05 + noise(i) * 0.02, hh = 0.1 + noise(i + 5) * 0.12; fill(img, rect(X(u), Y(0.7 - hh), w * ww, h * hh), [30, 28, 40, 1], r); fill(img, [[X(u - 0.006), Y(0.7 - hh), X(u + ww / 2), Y(0.7 - hh - 0.07), X(u + ww + 0.006), Y(0.7 - hh)]], [22, 20, 30, 1], r); for (let k = 0; k < 3; k++) if (noise(i * 3 + k) > 0.35) fill(img, rect(X(u + 0.01 + (k % 2) * 0.02), Y(0.7 - hh + 0.03 + (k >> 1) * 0.05), w * 0.01, h * 0.026), [255, 206, 128, 0.7 + 0.3 * Math.sin(t + i)], r); }
    sky(img, [[52, 46, 62], [22, 22, 34]], [x, Y(0.7), w, h * 0.3]); for (let i = 0; i < 14; i++) fill(img, rect(X(noise(i + 2)), Y(0.72 + noise(i) * 0.25), w * 0.05, Math.max(1, h * 0.004)), [255, 196, 120, 0.35], r);
  } else if (/drawing/.test(name)) {
    fill(img, rect(x, y, w, h), [233, 228, 214, 1], r); for (let k = 0; k < 6; k++) { const q = []; for (let i = 0; i <= 24; i++) q.push(X(0.1 + i / 30), Y(0.4 + Math.sin(i / 24 * Math.PI) * 0.07 * k)); for (let i = 24; i >= 0; i--) q.push(X(0.1 + i / 30), Y(0.404 + Math.sin(i / 24 * Math.PI) * 0.07 * k)); fill(img, [q], [58, 74, 96, 1], r); }
    for (let i = 1; i < 9; i++) fill(img, rect(X(0.1 + i * 0.089), Y(0.36), Math.max(1, w * 0.0015), h * 0.4), [58, 74, 96, 0.5], r);
  } else {
    const n = [...name].reduce((s, c) => (s * 31 + c.charCodeAt(0)) % 997, 7), a1 = [60 + noise(n) * 110, 70 + noise(n + 1) * 90, 80 + noise(n + 2) * 90];
    sky(img, [mix(a1, [235, 220, 200], 0.55), a1, mix(a1, [20, 24, 30], 0.6)], r); fill(img, ellipse(X(0.3 + noise(n + 3) * 0.4), Y(0.35), S * 0.1, S * 0.1), [250, 240, 220, 0.8], r); hill(0.7, 0.3, 4 + noise(n + 4) * 5, n, mix(a1, [30, 34, 40], 0.5)); hill(0.86, 0.18, 6, n * 2, mix(a1, [20, 22, 26], 0.75));
  }
  if (/1961/.test(name)) for (let j = Math.max(0, y | 0); j < Math.min(img.h, y + h); j++) for (let i = Math.max(0, x | 0), o = (j * img.w + i) * 4; i < Math.min(img.w, x + w); i++, o += 4) { const g = img.d[o] * 0.35 + img.d[o + 1] * 0.5 + img.d[o + 2] * 0.15; img.d[o] = g + 18; img.d[o + 1] = g + 8; img.d[o + 2] = g - 8; }
}

const val = (c, n, t, W, d) => { const v = sample(c, n, t, W); return v == null ? d : typeof v === 'string' ? px(v, W) : v; };
const A = (a = 'center') => [/left/i.test(a) ? 0 : /right/i.test(a) ? 1 : 0.5, /top/i.test(a) ? 0 : /bottom/i.test(a) ? 1 : 0.5];
function textBox(c, text, t, W) {
  const f = font(c.font, c.weight ?? 600, c.italic), size = val(c, 'size', t, 1, 72) * val(c, 'scale', t, 1, 1), lh = size * (c.lineHeight || 1.15), pad = (c.padding || 0) * val(c, 'scale', t, 1, 1);
  const lines = (c.uppercase ? text.toUpperCase() : text).split('\n'), ws = lines.map((l) => measure(f, l.replace(/\*/g, ''), size, c.tracking)), w = Math.max(...ws, 1);
  return { f, size, lh, pad, lines, ws, w: w + pad * 2, h: lh * lines.length + pad * 2 };
}
function boxOf(c, t, P) {
  const W = P.width, H = P.height, s = val(c, 'scale', t, 1, 1);
  let w, h, tb;
  if (c.type === 'text' || c.type === 'number') { tb = textBox(c, c.type === 'text' ? c.text : numText(c, t), t, W); w = tb.w; h = tb.h; }
  else { const full = c.type === 'image' || c.type === 'video'; w = val(c, 'w', t, W, full ? W : 400) * s; h = val(c, 'h', t, H, full ? H : 400) * s; }
  if (c.type === 'captions') { w = W * 0.7; h = H * 0.14; }
  const [ax, ay] = A(c.anchor), x = val(c, 'x', t, W, W / 2), y = val(c, 'y', t, H, c.type === 'captions' ? H * 0.78 : H / 2);
  return { x: x - w * ax, y: y - h * ay, w, h, rotation: val(c, 'rotation', t, 1, 0), tb };
}
const numText = (c, t) => { const p = Math.min(1, t / Math.min(1.8, c.duration * 0.7)); return (c.prefix || '') + ((c.from || 0) + ((c.to || 0) - (c.from || 0)) * (1 - (1 - p) ** 4)).toFixed(c.decimals || 0) + (c.suffix || ''); };

function grade(img, [sat, con, warm], a) { const d = img.d; for (let i = 0; i < d.length; i += 4) { const g = d[i] * 0.3 + d[i + 1] * 0.6 + d[i + 2] * 0.1; for (let q = 0; q < 3; q++) { const v = (g + (d[i + q] - g) * sat - 128) * con + 128 + (q === 0 ? warm : q === 2 ? -warm : 0); d[i + q] += (v - d[i + q]) * a; } } }
function effect(img, e, t) {
  const { d, w, h } = img, n = FX.findIndex((x) => x.id === e.type), a = e.amount ?? 0.5;
  if (n % 4 === 0) for (let i = 0; i < d.length; i += 4) { const v = (noise((i / 4) % 7919 + Math.floor(t * 24)) - 0.5) * 120 * a; d[i] += v; d[i + 1] += v; d[i + 2] += v; }
  else if (n % 4 === 1) for (let y = 0; y < h; y += 3) for (let x = 0, o = y * w * 4; x < w; x++, o += 4) { d[o] *= 1 - a * 0.6; d[o + 1] *= 1 - a * 0.6; d[o + 2] *= 1 - a * 0.6; }
  else if (n % 4 === 2) { const s = Math.round(4 + a * 20); for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) { const o = (y * w + x) * 4, q = ((y - (y % s)) * w + x - (x % s)) * 4; d[o] = d[q]; d[o + 1] = d[q + 1]; d[o + 2] = d[q + 2]; } }
  else { const c = color(e.color || '#FF8A3D'), s = Math.round(a * 14); for (let y = 0; y < h; y++) for (let x = 0; x < w - s; x++) { const o = (y * w + x) * 4; d[o] = d[o + s * 4]; d[o + 1] += (c[1] - d[o + 1]) * a * 0.2; } }
}
/** Eight frames side by side. */
function strip(kind, id) {
  const W = 160, H = 90, out = new Img(W * 8, H), n = [...String(id)].reduce((s, c) => s + c.charCodeAt(0), 0);
  for (let i = 0; i < 8; i++) {
    const f = new Img(W, H), p = (i + 0.5) / 8, e = 1 - (1 - p) ** 3;
    if (kind === 'template') { const [tid, pid] = id.split('.'), c = (PALETTES.find((x) => x.id === pid) || PALETTES[0]).colors, tpl = TEMPLATES.find((x) => x.id === tid), fo = font('', 700), k = n % 3; f.clear(30, 34, 38); fill(f, rect(k === 1 ? 0 : 16, k === 0 ? 24 : 0, (k === 1 ? 80 : 128) * e, k === 0 ? 42 : 90), color(c.at(-1), 1)); tpl.slots.slice(0, 2).forEach((s, j) => fill(f, glyphs(fo, s.default.slice(0, 18), j ? 8 : 13, 22, 44 + j * 14 + (1 - e) * 12), color(c[j ? 1 : 0], Math.min(1, e * 1.2)))); }
    else if (kind === 'effect') { scene(f, 'harbour', 2 + i * 0.12, [0, 0, W, H]); effect(f, { type: id, amount: 0.7 }, i); }
    else if (kind === 'filter') { scene(f, 'harbour', 2 + i * 0.12, [0, 0, W, H]); grade(f, FILTERS.find((x) => x.id === id).g, 1); }
    else if (kind === 'transition') { scene(f, 'harbour', 2, [0, 0, W, H]); const m = n % 5; if (m === 0) scene(f, 'village', 1, [W * (1 - e), 0, W, H]); else if (m === 1) scene(f, 'village', 1, [0, H * (1 - e), W, H]); else if (m === 2) { const o = new Img(W, H); scene(o, 'village', 1, [0, 0, W, H]); for (let q = 0; q < f.d.length; q++) f.d[q] += (o.d[q] - f.d[q]) * p; } else { const o = new Img(W, H), r = e * 110; scene(o, 'village', 1, [0, 0, W, H]); for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) if (m === 3 ? Math.hypot(x - 80, y - 45) < r : (x + y * (n % 3)) % 40 < e * 40) new Uint32Array(f.d.buffer)[y * W + x] = new Uint32Array(o.d.buffer)[y * W + x]; } }
    else { f.clear(43, 49, 54); const s = 34, dx = n % 3 === 0 ? (1 - e) * -50 : 0, dy = n % 3 === 1 ? (1 - e) * 40 : 0, z = n % 3 === 2 ? 0.4 + 0.6 * e : 1, fo = font('', 700), ww = measure(fo, 'Aa', s * z); fill(f, spin(glyphs(fo, 'Aa', s * z, 80 - ww / 2 + dx, 57 + dy), 80, 45, n % 4 === 0 ? (1 - e) * -40 : 0), [255, 255, 255, e]); }
    for (let y = 0; y < H; y++) out.d.set(f.d.subarray(y * W * 4, (y + 1) * W * 4), (y * W * 8 + i * W) * 4);
  }
  return png(out);
}
const strips = new Map();

function frame(t, w) {
  const P = project, k = w / P.width, h = Math.round((P.height * k) / 2) * 2, img = new Img(w, h), bg = color(P.background);
  img.clear(bg[0], bg[1], bg[2]);
  const cs = (b, r = 0) => spin(rect(b.x * k, b.y * k, b.w * k, b.h * k, r * k), (b.x + b.w / 2) * k, (b.y + b.h / 2) * k, b.rotation);
  for (const tr of P.tracks) if (!tr.hidden) for (const c of tr.clips) {
    if (c.hidden || c.type === 'audio' || t < c.start || t >= end(c)) continue;
    if (c.type === 'adjust') { grade(img, FILTERS.find((f) => f.id === c.filter)?.g || [1 + (c.saturation || 0), 1 + (c.contrast || 0), (c.temperature || 0) * 30], (c.mix ?? 1) * val(c, 'opacity', t - c.start, 1, 1)); for (const e of c.effects || []) effect(img, e, t); continue; }
    if (c.type === 'camera') { const o = Uint8ClampedArray.from(img.d), z = val(c, 'scale', t - c.start, 1, 1), ox = (val(c, 'x', t - c.start, P.width, P.width / 2) - P.width / 2) * k, oy = (val(c, 'y', t - c.start, P.height, P.height / 2) - P.height / 2) * k; const a = new Uint32Array(o.buffer), d = new Uint32Array(img.d.buffer); for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) { const sx = Math.round((x - w / 2) / z + w / 2 + ox), sy = Math.round((y - h / 2) / z + h / 2 + oy); d[y * w + x] = sx >= 0 && sy >= 0 && sx < w && sy < h ? a[sy * w + sx] : 0xff000000; } continue; }
    const lt = t - c.start, b = boxOf(c, lt, P), left = c.duration - lt;
    let a = val(c, 'opacity', lt, 1, 1);
    const en = c.enter && c.enter.type !== 'none' ? Math.min(1, lt / (c.enter.duration || 0.5)) : 1, ex = c.exit && c.exit.type !== 'none' ? Math.min(1, left / (c.exit.duration || 0.35)) : 1, e = 1 - (1 - en) ** 3;
    a *= e * ex;
    if (c.enter?.type === 'rise') b.y += 56 * (1 - e); if (c.enter?.type === 'slideRight') b.x -= 140 * (1 - e);
    if (c.type === 'video' || c.type === 'image') {
      const d = c.transition?.duration || 0.5;
      if (c.transition && lt < d) { const p = lt / d, prev = tr.clips.find((q) => Math.abs(end(q) - c.start) < 0.02); if (/push/.test(c.transition.type) && prev) { scene(img, prev.src, (prev.trim || 0) + prev.duration * (prev.speed || 1) + lt, [-w * p, 0, w, h]); scene(img, c.src, lt * (c.speed || 1), [w * (1 - p), 0, w, h]); continue; } a *= p; }
      const r = [b.x * k, b.y * k, b.w * k, b.h * k];
      if (c.shadow) fill(img, cs({ ...b, x: b.x - 8, y: b.y + 6, w: b.w + 16, h: b.h + 16 }, 14), [0, 0, 0, 0.3 * a]);
      if (a > 0.99) scene(img, c.src, (c.trim || 0) + lt * (c.speed || 1), r);
      else { const o = new Img(w, h); o.d.set(img.d); scene(o, c.src, (c.trim || 0) + lt * (c.speed || 1), r); for (let i = 0; i < img.d.length; i++) img.d[i] += (o.d[i] - img.d[i]) * a; }
      const br = c.brightness || 0, sat = 1 + val(c, 'saturation', lt, 1, 0); if (br || sat !== 1) for (let i = 0; i < img.d.length; i += 4) { const g = img.d[i] * 0.3 + img.d[i + 1] * 0.6 + img.d[i + 2] * 0.1; for (let q = 0; q < 3; q++) img.d[i + q] = g + (img.d[i + q] - g) * sat + br * 255; }
    } else if (c.type === 'shape') {
      const cx = (b.x + b.w / 2) * k, cy = (b.y + b.h / 2) * k, n = c.points || 5, star = c.shape === 'star';
      const shp = c.shape === 'ellipse' ? ellipse(cx, cy, (b.w * k) / 2, (b.h * k) / 2) : star || c.shape === 'polygon' ? [Array.from({ length: star ? n * 2 : n }, (_, i) => { const q = (i / (star ? n * 2 : n)) * Math.PI * 2 - Math.PI / 2, R = star && i % 2 ? 0.42 : 1; return [cx + Math.cos(q) * R * (b.w * k) / 2, cy + Math.sin(q) * R * (b.h * k) / 2]; }).flat()] : rect(b.x * k, b.y * k, b.w * k * (c.enter?.type === 'wipe' ? e : 1), b.h * k, (c.radius || 0) * k);
      fill(img, spin(shp, cx, cy, b.rotation), color(c.shape === 'line' && c.stroke ? c.stroke : c.fill, a));
    } else if (b.tb) drawText(img, c, b, k, a);
    else if (c.type === 'chart') {
      const mx = Math.max(...c.data.map((d) => d.value)), n = c.data.length, f = font('Segoe UI', 600), gr = Math.min(1, lt / 0.9);
      c.data.forEach((d, i) => { const bw = (b.w / n) * 0.62, bh = (b.h - 90) * (d.value / mx) * (1 - (1 - gr) ** 3), x = b.x + (b.w / n) * (i + 0.19); fill(img, rect(x * k, (b.y + b.h - 50 - bh) * k, bw * k, bh * k, 4 * k), color(d.color || c.fill || '#ffffff', a)); const lw = measure(f, d.label, 30 * k); fill(img, glyphs(f, d.label, 30 * k, (x + bw / 2) * k - lw / 2, (b.y + b.h - 8) * k), [255, 255, 255, a]); });
    } else if (c.type === 'captions') {
      const st = styleRow(c.style), i = c.words.findLastIndex((q) => q.t <= lt);
      if (i < 0 || (lt > c.words[i].t + c.words[i].d + 0.9)) continue;
      let s = i; while (s > 0 && i - s < 4 && !/[.,]$/.test(c.words[s - 1].w)) s--;
      let z = i; while (z < c.words.length - 1 && z - s < 4 && !/[.,]$/.test(c.words[z].w)) z++;
      captionLine(img, c.words.slice(s, z + 1).map((q) => q.w), i - s, st, w / 2, (b.y + b.h / 2) * k, P.height * 0.064 * k, a);
    }
  }
  return img;
}
function drawText(img, c, b, k, a) {
  const { f, size, lh, pad, lines, ws } = b.tb, cx = (b.x + b.w / 2) * k, cy = (b.y + b.h / 2) * k, tr = c.tracking || 0;
  if (c.background) fill(img, spin(rect(b.x * k, b.y * k, b.w * k, b.h * k, (c.radius || 0) * k), cx, cy, b.rotation), color(c.background, a));
  lines.forEach((l, i) => {
    const free = b.w - pad * 2 - ws[i], al = c.align || 'center', y = b.y + pad + lh * i + (lh - (f.asc + f.desc) * size) / 2 + f.asc * size;
    let x = b.x + pad + (al === 'left' ? 0 : al === 'right' ? free : free / 2);
    l.split('*').forEach((part, j) => {
      const g = spin(glyphs(f, part, size * k, x * k, y * k, tr), cx, cy, b.rotation), off = 4 * k;
      if (c.shadow) fill(img, g.map((p) => p.map((v, q) => (q % 2 ? v + off : v))), [0, 0, 0, 0.35 * a]);
      fill(img, g, color(j % 2 ? c.highlight || '#F2B23E' : c.fill, a)); x += measure(f, part, size, tr);
    });
  });
}
function captionLine(img, ws, now, st, cx, cy, size, a) {
  const [id, , , hi, weight, face] = st, f = font(face ? face : id === 'editorial' || id === 'marker' ? 'Georgia' : id === 'terminal' ? 'Consolas' : '', weight), up = /punch|solo/.test(id);
  const parts = id === 'solo' ? [ws[now]] : ws, s = id === 'solo' ? size * 2 : size;
  const sizes = parts.map((q) => (id === 'duet' && (/^\*/.test(q) || q.length > 6) ? s * 1.35 : s)), txt = parts.map((q) => (up ? q.toUpperCase() : q).replace(/\*/g, ''));
  const gap = s * 0.26, lens = txt.map((q, i) => measure(f, q, sizes[i], -0.02)), total = lens.reduce((n, q) => n + q + gap, -gap);
  let x = cx - total / 2;
  if (/marker|terminal|bulletin/.test(id)) fill(img, rect(x - s * 0.5, cy - s * 0.95, total + s, s * 1.6, id === 'bulletin' ? 0 : s * 0.12), color(id === 'marker' ? '#FFFFFFF2' : id === 'bulletin' ? '#0D1B2AEB' : '#0B0F0DE6', a));
  txt.forEach((q, i) => {
    const cur = id === 'solo' || i === now, key = sizes[i] > s;
    if (cur && (id === 'block' || id === 'marker')) fill(img, rect(x - s * 0.14, cy + (id === 'marker' ? -s * 0.1 : -s * 0.8), lens[i] + s * 0.28, id === 'marker' ? s * 0.42 : s * 1.2, s * 0.08), color(hi, a));
    const g = glyphs(f, q, sizes[i], x, cy + s * 0.18, -0.02);
    if (id !== 'marker') fill(img, g.map((p) => p.map((v, j) => (j % 2 ? v + s * 0.05 : v))), [0, 0, 0, 0.5 * a]);
    fill(img, g, color(id === 'marker' ? '#1B1B1B' : (id === 'duet' ? key : id === 'sweep' ? i <= now : id === 'editorial' ? key : cur && id !== 'block') ? hi : '#FFFFFF', a * (id === 'duet' && i > now ? 0.0 : 1))); x += lens[i] + gap;
  });
}

/* ---- Sound ------------------------------------------------------------------------------------ */
const RATE = 24000;
const speechAt = (t) => { const w = WORDS.find((q) => t >= q.t && t < q.t + q.d); return w ? Math.sin(((t - w.t) / w.d) * Math.PI) ** 0.6 * (0.6 + 0.4 * noise(Math.floor(t * 14))) : 0; };
const CH = [[110, 164.8, 220, 277.2], [98, 146.8, 196, 246.9], [82.4, 123.5, 164.8, 207.7], [98, 146.8, 220, 246.9]];
const musicAt = (t) => { const c = CH[Math.floor(t / 4) % 4], p = (t % 4) / 4, e = Math.min(1, p * 6) * (1 - p * 0.5); let v = 0; for (const f of c) v += Math.sin(2 * Math.PI * f * t) * 0.5 + Math.sin(2 * Math.PI * f * 2.003 * t) * 0.16; const b = t % 0.8, n = c[(Math.floor(t / 0.8) % 3) + 1] * 2; return v * e * 0.16 + Math.sin(2 * Math.PI * n * t) * Math.exp(-b * 5) * 0.2; };
function soundOf(c, t) { return /voice/.test(c.src) ? (() => { const a = speechAt(t); return a ? a * (Math.sin(2 * Math.PI * (118 + 14 * Math.sin(t * 5)) * t) * 0.4 + Math.sin(2 * Math.PI * 720 * t) * 0.12 * noise(Math.floor(t * 30))) : 0; })() : musicAt(t); }
function wav(fn, dur) { const n = Math.floor(dur * RATE), b = Buffer.alloc(44 + n * 2); b.write('RIFF'); b.writeUInt32LE(36 + n * 2, 4); b.write('WAVEfmt ', 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22); b.writeUInt32LE(RATE, 24); b.writeUInt32LE(RATE * 2, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write('data', 36); b.writeUInt32LE(n * 2, 40); for (let i = 0; i < n; i++) b.writeInt16LE(Math.max(-1, Math.min(1, fn(i / RATE))) * 32000, 44 + i * 2); return b; }
let mixed = { key: '', data: null };
function audio() {
  const cs = project.tracks.filter((t) => !t.muted).flatMap((t) => t.clips.filter((c) => c.type === 'audio')), key = JSON.stringify([cs, length(project)]);
  if (mixed.key !== key) mixed = { key, data: wav((t) => { let v = 0; for (const c of cs) { const l = t - c.start; if (l < 0 || l > c.duration) continue; let g = c.volume ?? 1; if (c.fadeIn) g *= Math.min(1, l / c.fadeIn); if (c.fadeOut) g *= Math.min(1, (c.duration - l) / c.fadeOut); v += soundOf(c, l + (c.trim || 0)) * g; } return v; }, length(project)) };
  return mixed.data;
}
function peaks(m) { const per = 50, n = Math.floor((m.duration || 4) * per), out = []; for (let i = 0; i < n; i++) { const t = i / per; out.push(Math.round(255 * Math.min(1, /voice|anna/.test(m.src) ? speechAt(t % TALK) * 0.9 : /slow|music/.test(m.src) ? 0.25 + 0.5 * Math.exp(-(t % 0.8) * 3) * (0.7 + 0.3 * noise(Math.floor(t / 0.8))) + 0.1 * noise(i) : (0.1 + 0.25 * noise(i)) * (0.5 + 0.5 * Math.sin(t))))); } return { perSecond: per, peaks: out }; }

/* ---- Jobs and the pretend assistant --------------------------------------------------------------- */
let nextJob = 1; const stopped = new Set();
function job(kind, ms, steps, done) {
  const id = 'job' + nextJob++;
  (async () => {
    await wait(30);
    for (let i = 0; i <= 20; i++) {
      if (stopped.has(id)) return send('job', { id, kind, state: 'failed', progress: i / 20, message: 'Cancelled' });
      send('job', { id, kind, state: 'running', progress: i / 20, message: steps[Math.min(steps.length - 1, Math.floor((i / 20) * steps.length))] });
      await wait(ms / 20);
    }
    try { send('job', { id, kind, state: 'done', progress: 1, result: await done() }); } catch (e) { send('job', { id, kind, state: 'failed', message: e.message }); }
  })();
  return { job: id };
}
const addMedia = (m) => { if (!media.some((x) => x.src === m.src)) media.unshift(m); return m; };
let chatN = 1, talking = false;
async function chat({ text }) {
  const id = chatN++; talking = true;
  const say = async (full) => { for (const text of full.split('\n\n')) { if (!talking) return send('chat', { id, state: 'stopped' }); send('chat', { id, state: 'running', text }); await wait(700); } };
  send('chat', { id, state: 'running' });
  await wait(500);
  send('chat', { id, state: 'running', action: 'Read the project: 7 tracks, 15 clips' });
  await wait(700); if (!talking) return send('chat', { id, state: 'stopped' });
  if (/fail/i.test(text)) return send('chat', { id, state: 'failed', text: 'The agent stopped before finishing. Nothing was changed.' });
  const t1 = project.tracks.flatMap((t) => t.clips).filter((c) => c.type === 'text');
  if (t1[0]) { change([{ op: 'set', id: t1[0].id, props: { text: 'One boat a winter', size: 170 } }, ...(t1[1] ? [{ op: 'set', id: t1[1].id, props: { padding: 28 } }] : [])], 'Rewrote the opening title', 'Claude'); send('chat', { id, state: 'running', action: 'Rewrote the opening title' }); }
  await say('I changed the opening title to **One boat a winter**, because it is the line people will remember, and made it a little larger.\n\nThe name card has slightly more space around it too. If you preferred the old title, undo takes both back.');
  if (talking) send('chat', { id, state: 'done' }); talking = false;
}

/* ---- Server --------------------------------------------------------------------------------------------- */
const TYPE = { '.html': 'text/html; charset=utf-8', '.css': 'text/css; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.svg': 'image/svg+xml' };
const thumbs = new Map();
function picture(name, w, h, t) { const k = [name, w, h, t].join(); if (!thumbs.has(k)) { const i = new Img(w, h); scene(i, name, t, [0, 0, w, h]); thumbs.set(k, png(i)); } return thumbs.get(k); }
function ranged(req, res, data, type) {
  const m = /bytes=(\d+)-(\d*)/.exec(req.headers.range || '');
  if (!m) { res.writeHead(200, { 'content-type': type, 'content-length': data.length, 'accept-ranges': 'bytes' }); return res.end(data); }
  const a = +m[1], b = m[2] ? +m[2] : data.length - 1; res.writeHead(206, { 'content-type': type, 'content-range': `bytes ${a}-${b}/${data.length}`, 'content-length': b - a + 1, 'accept-ranges': 'bytes' }); res.end(data.subarray(a, b + 1));
}
const ENGINES = [
  { id: 'faster-whisper', name: 'faster-whisper', about: 'Accurate, with word timing', installed: true, offline: true, setup: '', models: [{ id: 'base', name: 'Base', about: 'Quick; fine for clear speech', megabytes: 145, installed: true, words: true, languages: '99 languages' }, { id: 'small', name: 'Small', about: 'Better with accents and names', megabytes: 484, installed: false, words: true, languages: '99 languages' }, { id: 'large-v3-turbo', name: 'Large v3 turbo', about: 'Most accurate; slow without a GPU', megabytes: 1620, installed: false, words: true, languages: '99 languages' }] },
  { id: 'vosk', name: 'Vosk', about: 'Light, for older PCs', installed: true, offline: true, setup: '', models: [{ id: 'small-en', name: 'Small English', about: 'Fast on any PC', megabytes: 40, installed: false, words: true, languages: 'English' }] },
  { id: 'whisper-cpp', name: 'whisper.cpp', about: 'Runs without Python', installed: false, offline: true, setup: 'Put whisper-cli.exe beside arcx.exe, or on your PATH, then reopen this panel.', models: [] },
];
const PROVIDERS = [['wikimedia', 'Wikimedia Commons', ['image', 'video', 'audio'], 0], ['openverse', 'Openverse', ['image', 'audio'], 0], ['nasa', 'NASA', ['image', 'video'], 0], ['archive', 'Internet Archive', ['video', 'audio'], 0], ['pexels', 'Pexels', ['image', 'video'], 1], ['freesound', 'Freesound', ['audio'], 1]].map(([id, name, kinds, key]) => ({ id, name, kinds, needsKey: !!key, hasKey: false, about: key ? 'Large library, free with your own key' : 'No key needed', keyUrl: 'https://example.org/', keyName: `ARCX_${id.toUpperCase()}_KEY` }));
const T = (id, name, group, about, duration, ...slots) => ({ id, name, group, about, duration, slots: slots.map(([k, label, d]) => ({ id: k, label, default: d })) });
const TEMPLATES = [T('open-big', 'Big title', 'Openings', 'One large line, then a smaller one', 4, ['title', 'Title', 'The boatbuilder'], ['line', 'Second line', 'A film in three parts']), T('open-split', 'Split frame', 'Openings', 'Colour on one side, words on the other', 5, ['title', 'Title', 'Start here'], ['line', 'Second line', 'What this is about']), T('open-stack', 'Stacked words', 'Openings', 'Three words that land one at a time', 3, ['a', 'First word', 'Wood'], ['b', 'Second word', 'Water'], ['c', 'Third word', 'Winter']),
  T('name-bar', 'Name bar', 'Name cards', 'A bar slides in with a name and a role', 4, ['name', 'Name', 'Anna Lindqvist'], ['role', 'Role', 'Boatbuilder']), T('name-line', 'Name with a line', 'Name cards', 'A thin line draws above the name', 4, ['name', 'Name', 'Anna Lindqvist'], ['role', 'Role', 'Boatbuilder']),
  T('list-three', 'Three points', 'Lists', 'Numbered points, one after another', 6, ['a', 'First', 'Choose the wood'], ['b', 'Second', 'Steam the planks'], ['c', 'Third', 'Let it rest']), T('quote', 'Quotation', 'Lists', 'A line of speech and who said it', 5, ['text', 'Quotation', 'The sea decides'], ['who', 'Who said it', 'Anna Lindqvist']),
  T('end-card', 'End card', 'Endings', 'Title, link and room for two videos', 6, ['title', 'Title', 'Thanks for watching'], ['link', 'Link', 'example.org']), T('end-follow', 'Follow', 'Endings', 'One line and a handle', 4, ['title', 'Title', 'More every week'], ['handle', 'Handle', '@example'])];
const SKILLS = [
  { id: 'review', name: 'Review the edit', about: 'Finds text that is too brief, too small or cut off, gaps, and missing credits. Changes nothing.', args: [] },
  { id: 'tighten', name: 'Cut the pauses', about: 'Removes silence from a recording and closes the gaps on every track, so captions and overlays stay in time.', args: [{ name: 'clip', type: 'clip', default: null, doc: 'The recording' }, { name: 'pause', type: 'number', default: 0.4, doc: 'Shortest pause to cut, in seconds' }, { name: 'level', type: 'number', default: -38, doc: 'What counts as silence, in decibels' }] },
  { id: 'score', name: 'Add a music bed', about: 'Composes music to the length of the project and dips it under speech.', args: [{ name: 'mood', type: 'mood', default: 'calm', doc: 'Kind of music' }, { name: 'volume', type: 'number', default: 0.35, doc: 'Level when nobody speaks' }] },
  { id: 'beats', name: 'Cut to the beat', about: 'Moves the cuts on a track onto the beats of the music.', args: [{ name: 'track', type: 'track', default: null, doc: 'Pictures to retime' }] },
  { id: 'reframe', name: 'Change the shape', about: 'Turns wide video into vertical or square and back, resizing titles and moving them with the frame.', args: [{ name: 'shape', type: 'choice:9:16,4:5,1:1,16:9', default: '9:16', doc: 'New shape' }, { name: 'fit', type: 'choice:cover,blur', default: 'cover', doc: 'Crop the picture, or show all of it over a blurred copy' }] },
];

const get = {
  '/api/project': () => state(), '/api/schema': () => schema, '/api/media': () => media,
  '/api/bounds': (q) => { const t = +q.get('t'), out = []; for (const tr of project.tracks) if (!tr.hidden) for (const c of tr.clips) if (c.type !== 'audio' && !c.hidden && t >= c.start && t < end(c)) { const { tb, ...b } = boxOf(c, t - c.start, project); out.push({ id: c.id, ...b }); } return out; },
  '/api/peaks': (q) => peaks(media.find((m) => m.src === q.get('src')) || { src: '' }),
  '/api/speech': () => ({ engines: ENGINES, voices: [{ id: 'win-hazel', name: 'Hazel', language: 'English (UK)', about: 'Windows voice' }, { id: 'win-david', name: 'David', language: 'English (US)', about: 'Windows voice' }, { id: 'piper-amy', name: 'Amy', language: 'English (US)', about: 'Piper, more natural' }] }),
  '/api/music': () => ({ moods: [['calm', 'Calm', 'Soft pads, slow piano', 68], ['warm', 'Warm', 'Plucked strings, gentle pulse', 84], ['curious', 'Curious', 'Light mallets for explainers', 96], ['driving', 'Driving', 'Steady bass and drums', 118], ['tense', 'Tense', 'Low drone, ticking', 90], ['bright', 'Bright', 'Upbeat and simple', 122]].map(([id, name, about, bpm]) => ({ id, name, about, bpm })), effects: [['whoosh', 'Whoosh', 'For fast moves and wipes'], ['click', 'Click', 'Buttons and small pops'], ['rise', 'Riser', 'Two seconds of build-up'], ['hit', 'Deep hit', 'For a big title'], ['shutter', 'Camera shutter', 'Freeze frames'], ['page', 'Page turn', 'Chapter changes'], ['tick', 'Clock tick', 'Countdowns']].map(([id, name, about]) => ({ id, name, about })) }),
  '/api/caption-looks': () => looks, '/api/credits': () => { const used = new Set(project.tracks.flatMap((t) => t.clips.map((c) => c.src))); return { text: Object.entries(project.credits || {}).filter(([s]) => used.has(s)).map(([, c]) => `"${c.title}" by ${c.author}, from ${c.source}. ${c.license}: ${c.page}`).join('\n') }; },
  '/api/skills': () => SKILLS, '/api/templates': () => ({ templates: TEMPLATES, palettes: PALETTES }), '/api/stock/providers': () => PROVIDERS,
  '/api/agents': () => [{ id: 'claude', name: 'Claude Code', ready: true, setup: '' }, { id: 'codex', name: 'Codex', ready: false, setup: 'Install the Codex command line tool and sign in, then reopen this panel.' }],
  '/api/stock/search': async (q) => {
    await wait(700); const s = q.get('q'), kind = q.get('kind') || 'image', page = +q.get('page') || 1;
    if (/nothing/.test(s)) return { items: [], warnings: [], more: false };
    if (/error/.test(s)) throw new Bad('None of the sources answered. Check the internet connection and try again.');
    const T = ['Fishing boats at first light', 'Ålesund harbour, winter', 'Nets drying on the quay', 'Fog over the breakwater', 'Lighthouse keeper’s path', 'Wooden hull, detail', 'Rowing boat and buoys', 'North Sea swell', 'Harbour master’s office'], L = [['CC BY 4.0', 'by/4.0'], ['CC0', 'zero/1.0'], ['CC BY-SA 3.0', 'by-sa/3.0'], ['Public domain', '']];
    return { items: T.map((title, i) => ({ id: `${page}-${i}`, provider: PROVIDERS[i % 3].id, kind, title, author: ['Ingrid Solberg', 'NOAA', 'Tomás Reyes', 'K. Watanabe'][i % 4], license: L[i % 4][0], licenseUrl: L[i % 4][1] && `https://creativecommons.org/licenses/${L[i % 4][1]}/`, page: 'https://commons.wikimedia.org/wiki/Main_Page', thumb: `/mock/thumb/${kind}-${page}-${i}.png`, url: `/media/stock/${kind}-${page}-${i}`, width: 1920, height: 1280, duration: kind === 'image' ? 0 : 8 + i * 3, bytes: 2400000 + i * 910000 })), warnings: ['NASA did not answer in time, so its results are missing.'], more: page < 3 };
  },
};
const post = {
  '/api/ops': (b) => change(b.ops, b.label, b.by || 'you', b.merge), '/api/undo': () => step(past, future, 'Undo'), '/api/redo': () => step(future, past, 'Redo'),
  '/api/templates/apply': ({ id, palette, t, slots }) => { const tpl = TEMPLATES.find((x) => x.id === id), c = PALETTES.find((x) => x.id === palette).colors, tr = 'track' + (rev + 90); return change([{ op: 'addTrack', id: tr, index: project.tracks.length - 1, name: tpl.name }, { op: 'addTrack', id: tr + 'b', index: project.tracks.length, name: tpl.name + ' words' }, { op: 'add', track: tr, clip: { type: 'shape', shape: 'rect', start: t, duration: tpl.duration, x: '50%', y: '50%', w: 1200, h: 460, fill: c.at(-1), enter: { type: 'wipe' } } }, { op: 'add', track: tr + 'b', clip: { type: 'text', text: Object.values(slots).join('\n'), start: t, duration: tpl.duration, size: 90, fill: c[0], enter: { type: 'rise' } } }], `Add ${tpl.name.toLowerCase()}`, 'you'); },
  '/api/stock/fetch': ({ item: it }) => job('stock', 1400, ['Downloading'], () => { const ext = { image: 'jpg', video: 'mp4', audio: 'wav' }[it.kind], credit = { title: it.title, author: it.author, license: it.license, licenseUrl: it.licenseUrl, source: 'Wikimedia Commons', page: it.page }; const m = addMedia({ src: `media/${it.title.toLowerCase().replace(/\W+/g, '-')}.${ext}`, kind: it.kind, duration: it.duration, width: it.width, height: it.height, bytes: it.bytes, credit }); project = { ...project, credits: { ...project.credits, [m.src]: credit } }; return m; }),
  '/api/transcribe': (b) => { const m = ENGINES.flatMap((e) => e.models).find((x) => x.id === b.model); if (!m.installed && !b.allowDownload) throw new Bad(`The model ${m.name} is not on this PC.`); return job('transcribe', 4000, m.installed ? ['Listening', 'Timing the words'] : ['Downloading the model', 'Listening', 'Timing the words'], () => { m.installed = true; let tr = project.tracks.find((t) => t.name === 'Captions'); const ops = []; if (tr?.clips.length) ops.push({ op: 'remove', ids: tr.clips.map((c) => c.id) }); ops.push({ op: 'add', track: tr.id, clip: { type: 'captions', start: 1.2, duration: TALK, words: WORDS, style: b.style } }); change(ops, 'Add captions', 'Captions'); return { words: WORDS.length }; }); },
  '/api/speak': (b) => job('speak', 1500, ['Speaking'], () => addMedia({ src: `media/voice-${nextJob}.wav`, kind: 'audio', duration: Math.max(1, b.text.split(/\s+/).length * 0.36), bytes: 400000 })),
  '/api/music': (b) => job('music', 1600, ['Composing', 'Mixing'], () => addMedia({ src: `media/music-${b.mood}-${b.seed}.wav`, kind: 'audio', duration: b.seconds, bytes: b.seconds * 192000 })),
  '/api/effect': (b) => job('effect', 300, ['Making the sound'], () => addMedia({ src: `media/${b.id}.wav`, kind: 'audio', duration: 0.9, bytes: 90000 })),
  '/api/skills/run': (b) => job('skill', 2200, ['Reading the timeline', 'Listening for pauses', 'Editing'], () => { if (b.id === 'review') return { changed: false, summary: '2 to look at.', findings: [{ t: 12.2, text: 'The name card is on screen for 3.4 seconds but takes about 4 to read', fix: 'Make it a little longer.' }, { text: 'One picture needs a credit', fix: 'Add a credits card.' }] }; const c = project.tracks[2].clips[2]; if (c) change([{ op: 'trim', id: c.id, start: c.start, end: end(c) - 0.8 }], SKILLS.find((s) => s.id === b.id).name, 'Skill'); return { changed: true, summary: 'Cut 4 pauses. The video is 3.2 seconds shorter.' }; }),
  '/api/chat': (b) => { chat(b); return {}; }, '/api/chat/stop': () => { talking = false; return {}; },
  '/api/export': (b) => job('export', 5000, ['Mixing sound', 'Drawing frames', 'Drawing frames', 'Drawing frames', 'Checking the result'], () => { if (/fail/.test(b.name)) throw new Error('The disk D: is full. Free about 40 MB and try again.'); return { file: `D:\\Films\\boatbuilder\\out\\${b.name}.${b.format}`, bytes: 31400000, seconds: length(project), findings: b.format === 'webm' ? [] : [{ severity: 'warning', check: 'frozen', text: 'The picture does not change for 1.4 seconds', start: 17.5, end: 18.9, fix: 'Shorten the still, or give it a slow zoom.' }, { severity: 'note', check: 'loudness', text: 'Loudness is -18.2 LUFS, quieter than most online video', fix: 'Raise the voice a little.' }] }; }),
};

http.createServer(async (req, res) => {
  const u = new URL(req.url, 'http://x'), p = decodeURIComponent(u.pathname), q = u.searchParams;
  const json = (v, code = 200) => { const s = JSON.stringify(v); res.writeHead(code, { 'content-type': 'application/json' }); res.end(s); };
  try {
    if (p.startsWith('/api/') || p.startsWith('/media/')) { if ((req.headers['x-arcx-token'] || q.get('token')) !== TOKEN && !p.includes('/stock/')) return json({ error: 'This page is not allowed to use ArcX.' }, 403); }
    if (p === '/api/events') { res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-store' }); res.write(': hello\n\n'); listeners.add(res); req.on('close', () => listeners.delete(res)); return; }
    if (p === '/api/frame') { const w = Math.max(2, Math.min(3840, +q.get('w') || 640)) & ~1, f = frame(+q.get('t'), w); if (process.env.ARCX_MOCK_SLOW) await wait(120); res.writeHead(200, { 'content-type': 'application/octet-stream', 'x-width': f.w, 'x-height': f.h, 'x-rev': rev }); return res.end(Buffer.from(f.d.buffer)); }
    if (p === '/api/audio') return ranged(req, res, audio(), 'audio/wav');
    if (p === '/api/thumb') { const m = media.find((x) => x.src === q.get('src')); if (!m || m.kind === 'audio') return json({ error: 'No picture for that file.' }, 404); const h = +q.get('h') || 90, w = Math.round((h * m.width) / m.height); await wait(25); res.writeHead(200, { 'content-type': 'image/png', 'cache-control': 'max-age=600' }); return res.end(picture(m.src, w, h, +q.get('t') || 0)); }
    if (p === '/api/preview') { const k = q.get('kind') + q.get('id'); if (!strips.has(k)) strips.set(k, strip(q.get('kind'), q.get('id'))); res.writeHead(200, { 'content-type': 'image/png', 'cache-control': 'max-age=600' }); return res.end(strips.get(k)); }
    if (p === '/api/subtitles' && req.method === 'GET') { const f = q.get('format'), cs = project.tracks.flatMap((t) => t.clips.filter((c) => c.type === 'captions')), st = (t) => new Date(t * 1000).toISOString().slice(11, 23).replace('.', f === 'srt' ? ',' : '.'); let n = 0, out = f === 'vtt' ? 'WEBVTT\n\n' : ''; for (const c of cs) for (let i = 0; i < c.words.length; i += 6) { const l = c.words.slice(i, i + 6), txt = l.map((w) => w.w.replace(/\*/g, '')).join(' '); out += f === 'txt' ? txt + ' ' : `${f === 'srt' ? ++n + '\n' : ''}${st(c.start + l[0].t)} --> ${st(c.start + l.at(-1).t + l.at(-1).d)}\n${txt}\n\n`; } res.writeHead(200, { 'content-type': 'text/plain; charset=utf-8' }); return res.end(out); }
    if (p.startsWith('/mock/thumb/')) { res.writeHead(200, { 'content-type': 'image/png' }); return res.end(picture(p, 240, 160, 0)); }
    if (p === '/api/style-preview') { const i = new Img(320, 200); i.clear(62, 72, 77); captionLine(i, ['Make', 'every', '*word*'], 2, styleRow(q.get('id')), 160, 102, 34, 1); res.writeHead(200, { 'content-type': 'image/png' }); return res.end(png(i)); }
    if (p.startsWith('/media/')) { const s = p.slice(7), m = media.find((x) => x.src === s) || { src: s, duration: 6 }; return ranged(req, res, wav((t) => soundOf(m, t), Math.min(30, m.duration || 6)), 'audio/wav'); }
    if (req.method === 'POST') {
      const parts = []; for await (const c of req) parts.push(c); const body = Buffer.concat(parts);
      if (p === '/api/media') { const name = q.get('name').replace(/[\\/]/g, ''); await wait(300); const kind = /\.(png|jpe?g|webp|gif)$/i.test(name) ? 'image' : /\.(wav|mp3|m4a|ogg)$/i.test(name) ? 'audio' : /\.(mp4|mov|webm|mkv)$/i.test(name) ? 'video' : null; if (/\.cube$/i.test(name)) return json({ src: 'luts/' + name }); if (!kind) throw new Bad(`${name} is not a video, picture or sound that ArcX can read.`); return json(addMedia({ src: 'media/' + name, kind, duration: kind === 'image' ? 0 : 8, width: 1920, height: 1080, bytes: body.length })); }
      const c = /^\/api\/jobs\/(.+)\/cancel$/.exec(p); if (c) { stopped.add(c[1]); return json({}); }
      if (p === '/mock/reset') { project = seed(); past = []; future = []; rev++; send('project', { rev, by: 'Mock', label: 'Reset' }); return json({}); }
      if (p === '/mock/agent') { const b = JSON.parse(body); return json(change(b.ops, b.label, 'Claude')); }
      if (p === '/api/subtitles') {
        const at = (s) => s.replace(',', '.').split(':').reduce((n, x) => n * 60 + parseFloat(x), 0), ws = [];
        for (const m of body.toString().replace(/\r/g, '').matchAll(/([\d:]+[.,]\d+) *--> *([\d:]+[.,]\d+)[^\n]*\n([\s\S]*?)(?=\n\s*\n|$)/g)) { const a = at(m[1]), l = m[3].trim().split(/\s+/), d = (at(m[2]) - a) / l.length; l.forEach((w, i) => ws.push({ t: +(a + i * d).toFixed(3), d: +(d * 0.9).toFixed(3), w })); }
        if (!ws.length) throw new Bad(`No timed captions were found in ${q.get('name')}.`);
        return json(change([{ op: 'addTrack', id: 'track' + (rev + 50), index: project.tracks.length, name: 'Subtitles' }, { op: 'add', track: 'track' + (rev + 50), clip: { type: 'captions', start: 0, duration: ws.at(-1).t + ws.at(-1).d + 0.3, words: ws, style: 'clean' } }], 'Import subtitles', 'you'));
      }
      if (post[p]) return json(await post[p](body.length ? JSON.parse(body) : {}));
    } else if (get[p]) return json(await get[p](q));
    if (p.startsWith('/api/')) return json({ error: 'ArcX does not know that request.' }, 404);
    const file = path.join(UI, p === '/' ? 'index.html' : p);
    if (!file.startsWith(UI) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) { res.writeHead(404); return res.end(); }
    let data = fs.readFileSync(file); if (file.endsWith('.html')) data = data.toString().replace('__ARCX_TOKEN__', TOKEN);
    res.writeHead(200, { 'content-type': TYPE[path.extname(file)] || 'application/octet-stream', 'cache-control': 'no-store', 'content-security-policy': "default-src 'self'; img-src 'self' data: https:; media-src 'self' https:; style-src 'self'; script-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'" });
    res.end(data);
  } catch (e) { if (!(e instanceof Bad)) console.error(e); json({ error: e.message, issues: e.issues }, e instanceof Bad ? 400 : 500); }
}).listen(PORT, '127.0.0.1', () => console.log(`Mock ArcX at http://127.0.0.1:${PORT}`));
