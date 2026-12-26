// Library panels that need no server search: Media, Text, Elements, Audio, Skills, Settings.
import * as api from './api.js';
import * as act from './actions.js';
import { importSubtitles, isSubtitles } from './captions.js';
import * as F from './fields.js';
import { fail, menu, toast } from './float.js';
import { audition, auditioning, seek } from './player.js';
import { S, addMedia, emit, on, prefs, run, setPref } from './store.js';
import { carry } from './timeline.js';
import { KIND_ICON, base, button, bytes, clock, debounce, fill, h, icon, iconButton, link, plural, svg, title } from './util.js';
import { cheatSheet } from './commands.js';

/* ---- Files -------------------------------------------------------------------------- */
const uploads = new Set();
export async function importFiles(files, at) {
  const ok = [];
  for (const file of files) {
    if (isSubtitles(file.name)) { await importSubtitles(file); continue; }
    const u = { name: file.name, p: 0 };
    uploads.add(u); emit('uploads');
    try {
      const m = await api.upload(file, (p) => { u.p = p; emit('uploads'); });
      addMedia(m); ok.push(m);
    } catch (e) { fail(e); }
    uploads.delete(u); emit('uploads');
  }
  if (at && ok.length) { let t = at.t; act.place(ok.map((m) => { const c = act.mediaClip(m, t); t = c.start + c.duration; return c; })); }
  else if (ok.length) toast(`${ok.length > 1 ? plural(ok.length, 'file') : base(ok[0].src)} added to Media.`);
  return ok;
}
export function chooseFiles() {
  const i = h('input', { type: 'file', multiple: true, accept: 'video/*,image/*,audio/*,.srt,.vtt', hidden: true });
  i.addEventListener('change', () => { importFiles([...i.files]); i.remove(); });
  document.body.append(i);
  i.click();
}

export const thumbOf = (m, hgt = 180) => api.url('/api/thumb', { src: m.src, t: m.kind === 'video' ? Math.min(1, (m.duration || 0) / 3).toFixed(2) : 0, h: hgt });

/** Dragging to the timeline, clicking to add at the playhead. */
export function draggable(el, clip, ghost, name) {
  el.addEventListener('pointerdown', (e) => {
    if (e.target.closest('.stop')) return;
    carry(e, clip(), ghost(), null);
  });
  el.addEventListener('keydown', (e) => { if (e.key === 'Enter' && e.target === el) { e.preventDefault(); act.place({ start: S.time, ...clip() }); } });
  el.setAttribute('aria-label', name);
  el.tabIndex = 0;
  el.setAttribute('role', 'button');
}

/* ---- Media ----------------------------------------------------------------------------- */
export function mediaPanel() {
  let kind = 'all', query = '';
  const grid = h('div', { class: 'grid' });
  const none = h('div', { class: 'blank' });
  const bar = h('div', { class: 'uploads' });
  const search = h('input', { type: 'search', class: 'field txt', placeholder: 'Search files', 'aria-label': 'Search files', oninput: () => { query = search.value.toLowerCase(); draw(); } });
  const tabs = F.segments({ label: 'Show', value: 'all', options: [['all', 'All'], ['video', 'Video'], ['image', 'Pictures'], ['audio', 'Sound']].map(([value, label]) => ({ value, label })), onchange: (v) => { kind = v; draw(); } });

  const cards = new Map();
  function card(m) {
    let c = cards.get(m.src);
    if (c && c.m === m) return c.el;
    const audio = m.kind === 'audio';
    const pic = h('div', { class: 'card-pic' + (audio ? ' snd' : '') }, audio ? icon('audio', 22) : h('img', { src: thumbOf(m), alt: '', loading: 'lazy', draggable: 'false', onerror: (e) => e.target.replaceWith(icon(KIND_ICON[m.kind], 22)) }),
      m.kind !== 'image' && h('span', { class: 'card-len' }, clock(m.duration)));
    const add = iconButton('plus', 'Add at the playhead', (e) => { e.stopPropagation(); act.place(act.mediaClip(m)); }, { size: 16, class: 'stop card-add' });
    const el = h('div', { class: 'card' }, pic, h('span', { class: 'card-name', title: m.src }, base(m.src)));
    draggable(el, () => act.mediaClip(m), () => pic.cloneNode(true), `${base(m.src)}, ${m.kind}`);
    const wrap = h('div', { class: 'card-wrap', oncontextmenu: (e) => { e.preventDefault(); cardMenu(m, { x: e.clientX, y: e.clientY }); } }, el, add,
      audio && listenButton(api.mediaUrl(m.src)));
    cards.set(m.src, c = { m, el: wrap, name: el.lastChild });
    return wrap;
  }
  function draw() {
    const used = new Set();
    for (const t of S.project?.tracks || []) for (const c of t.clips) if (c.src) used.add(c.src);
    const list = S.media.filter((m) => (kind === 'all' || m.kind === kind) && m.src.toLowerCase().includes(query));
    const els = list.map((m) => { const e = card(m); e.classList.toggle('used', used.has(m.src)); return e; });
    if (els.length !== grid.children.length || els.some((e, i) => e !== grid.children[i])) fill(grid, els);
    none.hidden = list.length > 0;
    if (!list.length) fill(none, S.media.length ? [h('p', null, query ? `Nothing called “${search.value}”.` : 'None of these yet.')] : [
      h('i', { class: 'stroke' }), h('p', null, 'Drop files here to start'), h('small', null, 'Video, pictures or sound. They are copied into the project folder.')]);
  }
  on('uploads', () => fill(bar, [...uploads].map((u) => h('div', { class: 'up' }, h('span', null, u.name), h('progress', { max: 1, value: u.p, 'aria-label': `Adding ${u.name}` })))));
  on('media', draw);
  on('project', debounce(draw, 120));
  draw();
  return [h('div', { class: 'pn-tools' }, search, button('Import', chooseFiles, { icon: 'upload' })), h('div', { class: 'pn-tools' }, tabs), bar, h('div', { class: 'pn-scroll' }, grid, none)];
}

function cardMenu(m, at) {
  const c = m.credit;
  menu([
    { label: 'Add at the playhead', icon: 'plus', run: () => act.place(act.mediaClip(m)) },
    { label: 'Add at the end', run: () => act.place(act.mediaClip(m, S.length)) },
    m.kind !== 'image' && { label: 'Make captions from this', icon: 'captions', run: () => emit('transcribe', m.src) }, '-',
    { label: 'Copy file name', icon: 'copy', run: () => navigator.clipboard?.writeText(m.src) },
    { head: [m.width && `${m.width} × ${m.height}`, m.duration && clock(m.duration), bytes(m.bytes)].filter(Boolean).join(', ') },
    c && { head: `${c.author || 'Unknown author'}, ${c.license}` },
  ], at);
}

export function listenButton(src) {
  const b = iconButton('play', 'Listen', (e) => { e.stopPropagation(); audition(src); }, { size: 16, class: 'stop listen' });
  const draw = () => { const on2 = auditioning() === src; b.replaceChildren(icon(on2 ? 'stop' : 'play', 16)); b.dataset.tip = on2 ? 'Stop' : 'Listen'; b.setAttribute('aria-label', b.dataset.tip); };
  on('audition', () => { if (b.isConnected) draw(); });
  return b;
}

/* ---- Text --------------------------------------------------------------------------------- */
const unit = () => Math.min(S.project.width, S.project.height) / 1080;
const sized = (o) => { const u = unit(); const out = { ...o }; for (const k of ['size', 'padding', 'radius', 'strokeWidth', 'w', 'h']) if (typeof out[k] === 'number') out[k] = Math.round(out[k] * u); return out; };
const TEXTS = [
  ['Title', 'Your title here', { size: 128, weight: 700, tracking: -0.03, lineHeight: 1, enter: { type: 'rise' } }],
  ['Subtitle', 'A line that explains it', { size: 56, weight: 500, y: '62%', enter: { type: 'fade' } }],
  ['Name and role', 'Anna Lindqvist\nBoatbuilder', { size: 44, weight: 600, align: 'left', anchor: 'bottomLeft', x: '6%', y: '90%', background: '#101214E6', padding: 22, radius: 6, enter: { type: 'slideRight' }, exit: { type: 'fade' } }],
  ['Highlighted word', 'Say it *clearly*', { size: 104, weight: 800, highlight: '#F2B23E', tracking: -0.02, enter: { type: 'words' } }],
  ['Label', 'Chapter one', { size: 34, weight: 700, uppercase: true, tracking: 0.12, fill: '#111315', background: '#FFFFFF', padding: 16, radius: 3, enter: { type: 'wipe' } }],
  ['Outline', 'Outline', { size: 180, weight: 900, uppercase: true, fill: '#FFFFFF00', stroke: '#FFFFFF', strokeWidth: 3, enter: { type: 'grow' } }],
  ['Typewriter', 'Typed as you watch', { size: 52, font: 'Consolas', weight: 400, enter: { type: 'typewriter' } }],
  ['Quotation', 'The sea decides when\nthe work is done.', { size: 72, font: 'Georgia', weight: 400, italic: true, lineHeight: 1.2, enter: { type: 'blur' } }],
];
export function textPanel() {
  return [h('div', { class: 'pn-scroll' }, h('div', { class: 'presets' }, TEXTS.map(([name, text, o]) => {
    const px = Math.max(12, Math.min(26, (o.size || 60) / 5.2));
    const clean = text.split('*');
    const sample = h('span', { class: 'preset-text', style: {
      fontSize: px + 'px', fontWeight: o.weight, fontFamily: o.font ? `"${o.font}"` : null, fontStyle: o.italic ? 'italic' : null, letterSpacing: (o.tracking || 0) + 'em', lineHeight: o.lineHeight || 1.15,
      textTransform: o.uppercase ? 'uppercase' : null, textAlign: o.align || 'center', color: o.stroke ? 'transparent' : o.fill || null, WebkitTextStroke: o.stroke ? '1px currentColor' : null,
      background: o.background, padding: o.background ? '4px 8px' : null, borderRadius: o.background ? '2px' : null } }, clean.map((s, i) => (i % 2 ? h('span', { style: { color: o.highlight } }, s) : s)));
    if (o.stroke) { sample.style.webkitTextStrokeColor = '#fff'; }
    const el = h('div', { class: 'preset', onclick: () => act.place(make()) }, h('div', { class: 'preset-pic' }, sample), h('span', null, name));
    const make = () => ({ type: 'text', text, start: S.time, duration: 3, ...sized(o) });
    draggable(el, make, () => el.firstChild.cloneNode(true), `${name} text`);
    return el;
  })))];
}

/* ---- Elements --------------------------------------------------------------------------------- */
const pic = (...kids) => svg('svg', { viewBox: '0 0 64 40', width: 64, height: 40, class: 'el-pic', 'aria-hidden': 'true' }, ...kids);
const P = (d, o) => svg('path', { d, ...o });
const DATA = [{ label: 'Mon', value: 32 }, { label: 'Tue', value: 48 }, { label: 'Wed', value: 41 }, { label: 'Thu', value: 67 }];
const ELEMENTS = [
  ['Shapes', [
    ['Rectangle', { type: 'shape', shape: 'rect', w: 560, h: 320, radius: 12, fill: '#E9ECEF' }, () => pic(svg('rect', { x: 12, y: 8, width: 40, height: 24, rx: 2 }))],
    ['Ellipse', { type: 'shape', shape: 'ellipse', w: 360, h: 360, fill: '#E9ECEF' }, () => pic(svg('circle', { cx: 32, cy: 20, r: 13 }))],
    ['Line', { type: 'shape', shape: 'line', w: 640, h: 8, stroke: '#E9ECEF', strokeWidth: 8, keys: { draw: [{ t: 0, v: 0 }, { t: 0.6, v: 1, ease: 'outQuart' }] } }, () => pic(P('M12 20h40', { class: 'ln' }))],
    ['Polygon', { type: 'shape', shape: 'polygon', points: 6, w: 360, h: 360, fill: '#E9ECEF' }, () => pic(P('M32 6l12 7v14l-12 7-12-7V13z'))],
    ['Star', { type: 'shape', shape: 'star', points: 5, w: 360, h: 360, fill: '#E9ECEF' }, () => pic(P('M32 5l4.4 9.9 10.6 1.2-7.9 7.2 2.2 10.500L32 28.500l-9.3 5.3 2.2-10.5-7.9-7.2 10.6-1.200z'))],
    ['Full-frame colour', { type: 'shape', shape: 'rect', w: '100%', h: '100%', fill: '#16191C' }, () => pic(svg('rect', { x: 6, y: 4, width: 52, height: 32, class: 'full' }))],
  ]],
  ['Numbers and charts', [
    ['Counter', { type: 'number', from: 0, to: 1250, size: 160, weight: 700, tracking: -0.03 }, () => h('span', { class: 'el-num' }, '1250')],
    ['Percentage', { type: 'number', from: 0, to: 86, suffix: '%', size: 160, weight: 700, tracking: -0.03 }, () => h('span', { class: 'el-num' }, '86%')],
    ['Bar chart', { type: 'chart', chart: 'bar', w: 900, h: 480, data: DATA }, () => pic(P('M12 8h30v5H12zM12 17.500h40v5H12zM12 27h22v5H12z'))],
    ['Column chart', { type: 'chart', chart: 'column', w: 900, h: 560, data: DATA }, () => pic(P('M14 20h7v14h-7zM24 12h7v22h-7zM34 16h7v18h-7zM44 6h7v28h-7z'))],
    ['Line chart', { type: 'chart', chart: 'line', w: 900, h: 520, data: DATA }, () => pic(P('M10 30l12-9 11 4 11-13 10-4', { class: 'ln' }))],
    ['Donut chart', { type: 'chart', chart: 'donut', w: 560, h: 560, data: DATA }, () => pic(svg('circle', { cx: 32, cy: 20, r: 11, class: 'ring' }), P('M32 9a11 11 0 0 1 9.5 16.5', { class: 'ring on' }))],
  ]],
];
export function elementsPanel() {
  return [h('div', { class: 'pn-scroll' }, ELEMENTS.map(([head, list]) => h('section', { class: 'pn-sec' }, h('h3', null, head), h('div', { class: 'els' }, list.map(([name, o, art]) => {
    const make = () => ({ start: S.time, duration: 4, enter: { type: 'fade' }, ...sized(o) });
    const el = h('div', { class: 'el', onclick: () => act.place(make()) }, h('div', { class: 'el-box' }, art()), h('span', null, name));
    draggable(el, make, () => el.firstChild.cloneNode(true), name);
    return el;
  })))))];
}

/* ---- Audio ------------------------------------------------------------------------------------- */
export function audioPanel() {
  const body = h('div', { class: 'pn-scroll' });
  let music = null, speech = null, tab = 'music', seed = 1 + Math.floor(Math.random() * 998), mood = '', length = 'fit', made = [];
  const tabs = F.segments({ label: 'Kind of sound', value: tab, options: [['music', 'Music'], ['effects', 'Effects'], ['voice', 'Voiceover']].map(([value, label]) => ({ value, label })), onchange: (v) => { tab = v; draw(); } });
  const row = (l, ...c) => h('div', { class: 'row' }, h('span', { class: 'lab' }, l), c);

  const result = (m, trackName) => { addMedia(m); made = [{ ...m, track: trackName }, ...made].slice(0, 6); draw(); };
  const madeList = (kind) => { const l = made.filter((m) => m.track === kind); return l.length > 0 && h('section', { class: 'pn-sec' }, h('h3', null, 'Just made'), l.map((m) => soundRow(base(m.src), clock(m.duration), api.mediaUrl(m.src), () => act.mediaClip(m)))); };

  async function draw() {
    if (tab === 'voice' ? !speech : !music) fill(body, h('div', { class: 'blank' }, h('p', null, 'Loading')));
    try { tab === 'voice' ? (speech ||= await api.get('/api/speech')) : (music ||= await api.get('/api/music')); }
    catch (e) { return fill(body, h('div', { class: 'blank' }, h('p', null, e.message), button('Try again', draw))); }
    ({ music: drawMusic, effects: drawEffects, voice: drawVoice })[tab]();
  }
  function drawMusic() {
    mood ||= music.moods[0]?.id;
    const seedField = F.number({ label: 'Variation', value: seed, min: 0, max: 99999, oninput: (v) => { seed = Math.round(v); }, onchange: (v) => { seed = Math.round(v); } });
    const bpm = music.moods.find((m) => m.id === mood)?.bpm;
    const make = button('Make music', async () => {
      make.disabled = true; make.lastChild.textContent = 'Making music';
      const seconds = length === 'fit' ? Math.max(4, Math.ceil(S.length || 30)) : length;
      try { result(await run('/api/music', { mood, seconds, bpm, seed }, { label: `Music, ${mood}` }), 'Music'); }
      catch (e) { fail(e); } finally { make.disabled = false; make.lastChild.textContent = 'Make music'; }
    }, { class: 'primary wide' });
    fill(body,
      h('div', { class: 'moods', role: 'radiogroup', 'aria-label': 'Mood' }, music.moods.map((m) => h('button', { type: 'button', class: 'mood', role: 'radio', 'aria-checked': String(m.id === mood), onclick: () => { mood = m.id; drawMusic(); } }, h('b', null, m.name), h('small', null, m.about)))),
      h('div', { class: 'form' }, row('Length', F.segments({ label: 'Length', value: length, options: [['fit', 'Project'], [15, '15 s'], [30, '30 s'], [60, '60 s']].map(([value, label]) => ({ value, label })), onchange: (v) => { length = v; } })),
        row('Variation', seedField, iconButton('shuffle', 'Another variation', () => { seed = Math.floor(Math.random() * 1000); seedField.set(seed); }, { size: 16 })), make),
      madeList('Music'));
  }
  function drawEffects() {
    fill(body, music.effects.map((x) => {
      let file = null;
      const get = async () => (file ||= await run('/api/effect', { id: x.id, seed: 1 }, { label: x.name }).then((m) => { addMedia(m); return m; }));
      const listen = iconButton('play', 'Listen', async () => { try { audition(api.mediaUrl((await get()).src)); } catch (e) { fail(e); } }, { size: 16 });
      return h('div', { class: 'snd-row' }, listen, h('span', { class: 'snd-name' }, x.name, h('small', null, x.about)),
        iconButton('plus', 'Add at the playhead', async () => { try { act.place(act.mediaClip({ ...(await get()), track: 'Effects' })); } catch (e) { fail(e); } }, { size: 16 }));
    }));
  }
  let script = '', voice = '', rate = 1;
  function drawVoice() {
    const have = speech.voices.filter((v) => v.installed !== false);
    voice ||= have[0]?.id;
    if (!have.length) return fill(body, h('div', { class: 'blank' }, h('p', null, 'No voices found on this PC.'), h('small', null, 'Add one in Windows Settings, under Time and language, Speech.')));
    const ta = F.text({ label: 'Words to speak', lines: 6, value: script, placeholder: 'Write what should be said', oninput: (v) => { script = v; go.disabled = !v.trim(); } });
    const go = button('Record voiceover', async () => {
      go.disabled = true; go.lastChild.textContent = 'Recording';
      const at = S.time;
      try { const m = await run('/api/speak', { text: script, voice, rate }, { label: 'Voiceover' }); result(m, 'Voice'); act.place(act.mediaClip({ ...m, track: 'Voice' }, at)); }
      catch (e) { fail(e); } finally { go.disabled = false; go.lastChild.textContent = 'Record voiceover'; }
    }, { class: 'primary wide', disabled: !script.trim() });
    fill(body, h('div', { class: 'form' }, ta,
      row('Voice', F.select({ label: 'Voice', value: voice, options: have.map((v) => ({ value: v.id, label: v.name, note: [v.language, v.offline === false ? 'Sends the text to an online service' : v.about].filter(Boolean).join(', ') })), onchange: (v) => { voice = v; } })),
      row('Pace', F.slider({ label: 'Pace', min: 0.6, max: 1.6, step: 0.05, value: rate, oninput: (v) => { rate = v; pace.textContent = v.toFixed(2) + 'x'; } }), pace), go,
      h('p', { class: 'fine' }, 'Goes on the Voice track at the playhead. Music set to dip under speech gets quieter while it plays.')), madeList('Voice'));
  }
  const pace = h('span', { class: 'fine num-out' }, '1.00x');
  draw();
  return [h('div', { class: 'pn-tools' }, tabs), body];
}

function soundRow(name, note, src, clip) {
  const el = h('span', { class: 'snd-name' }, name, h('small', null, note));
  draggable(el, clip, () => h('div', { class: 'card-pic snd' }, icon('audio', 22)), name);
  return h('div', { class: 'snd-row' }, listenButton(src), el, iconButton('plus', 'Add at the playhead', () => act.place(clip()), { size: 16 }));
}

/* ---- Skills ----------------------------------------------------------------------------------------- */
export function skillsPanel() {
  const body = h('div', { class: 'pn-scroll' });
  let list = null, open = '', moods = [];
  const finding = (f) => h('button', { type: 'button', class: 'finding', disabled: f.t == null && f.start == null, onclick: () => { seek(f.t ?? f.start); emit('reveal'); } }, f.text || f.problem, f.fix && h('small', null, f.fix));
  const draw = async () => {
    if (!list) {
      fill(body, h('div', { class: 'blank' }, h('p', null, 'Loading')));
      try { list = await api.get('/api/skills'); if (list.some((s) => s.args?.some((a) => a.type === 'mood'))) moods = (await api.get('/api/music')).moods; } catch (e) { return fill(body, h('div', { class: 'blank' }, h('p', null, e.message), button('Try again', draw))); }
    }
    if (!list.length) return fill(body, h('div', { class: 'blank' }, h('p', null, 'No skills are installed.')));
    fill(body, h('p', { class: 'fine lead' }, 'Longer jobs that edit the timeline for you. Each one is a single undo step.'), list.map((s) => {
      const on2 = open === s.id;
      return h('div', { class: 'skill' + (on2 ? ' open' : '') }, h('button', { type: 'button', class: 'skill-head', 'aria-expanded': String(on2), onclick: () => { open = on2 ? '' : s.id; draw(); } }, h('b', null, s.name), h('small', null, s.about), icon('right', 14)), on2 && form(s));
    }));
  };
  function form(s) {
    const args = Object.fromEntries((s.args || []).map((a) => [a.name, a.default ?? null]));
    const message = h('div', { class: 'fine' });
    const go = button('Run', async () => {
      go.disabled = true;
      try { const r = await run('/api/skills/run', { id: s.id, args }, { label: s.name, progress: (j) => { message.textContent = j.message || ''; } }); fill(message, r?.summary || r?.message || 'Done.', (r?.findings || []).map((f) => finding(f))); }
      catch (e) { message.textContent = ''; fail(e); } finally { go.disabled = false; }
    }, { class: 'primary' });
    return h('div', { class: 'form' }, (s.args || []).map((a) => {
      const set = (v) => { args[a.name] = v; }, lab = title(a.name);
      const fine = !Number.isInteger(a.default) || Math.abs(a.default) < 2, all = [{ value: null, label: a.doc.length < 34 ? 'Find it for me' : 'Automatic' }];
      let options = /^choice:/.test(a.type) ? a.type.slice(7).split(',').map((v) => ({ value: v, label: /^\d/.test(v) ? v : title(v) })) : null;
      if (a.type === 'clip') { options = [...all, ...S.project.tracks.flatMap((t) => t.clips).map((x) => ({ value: x.id, label: act.clipName(x).slice(0, 40), note: `at ${clock(x.start)}` }))]; if (S.selection.size === 1) args[a.name] = [...S.selection][0]; }
      if (a.type === 'track') options = [...all, ...S.project.tracks.map((t) => ({ value: t.id, label: act.trackName(t) }))];
      if (a.type === 'mood') options = moods.map((m) => ({ value: m.id, label: m.name, note: m.about }));
      const c = a.type === 'number' ? F.number({ label: lab, value: a.default, step: fine ? 0.05 : 1, digits: fine ? 2 : 0, oninput: set, onchange: set })
        : a.type === 'bool' ? F.toggle({ label: lab, value: a.default, onchange: set })
          : options ? F.select({ label: lab, value: args[a.name], options, onchange: set })
            : F.text({ label: lab, value: a.default ?? '', oninput: set, onchange: set });
      return h('div', { class: 'row' }, h('span', { class: 'lab', 'data-tip': a.doc, 'data-side': 'right' }, lab), c);
    }), h('div', { class: 'row end' }, message, go));
  }
  draw();
  return [body];
}

/* ---- Settings ------------------------------------------------------------------------------------------- */
export function settingsPanel() {
  const row = (l, c, note) => h('div', { class: 'row' }, h('span', { class: 'lab' }, l), c, note && h('small', { class: 'fine note' }, note));
  const seg = (label, key, options) => F.segments({ label, value: prefs[key], options: options.map(([value, l]) => ({ value, label: l })), onchange: (v) => setPref(key, v) });
  const sw = (label, key) => { const t = F.toggle({ label, value: prefs[key], onchange: (v) => setPref(key, v) }); on('prefs', () => t.set(prefs[key])); return t; };
  const where = h('p', { class: 'fine path' });
  const show = () => { where.textContent = S.path; };
  on('rev', show); show();
  return [h('div', { class: 'pn-scroll' },
    h('section', { class: 'pn-sec form' }, h('h3', null, 'Appearance'), row('Theme', seg('Theme', 'theme', [['dark', 'Dark'], ['light', 'Light'], ['system', 'System']])),
      row('Effects', seg('Effects', 'effects', [['auto', 'Auto'], ['full', 'Full'], ['reduced', 'Reduced']]), 'Reduced turns off blur behind panels. Auto does this on PCs with one or two cores.'),
      row('Track height', seg('Track height', 'rows', [['compact', 'Low'], ['normal', 'Medium'], ['tall', 'Tall']]))),
    h('section', { class: 'pn-sec form' }, h('h3', null, 'Editing'), row('Snapping', sw('Snapping', 'snap')), row('Ripple edits', sw('Ripple edits', 'ripple')), row('Follow playhead', sw('Follow the playhead while playing', 'follow')), row('Safe margins', sw('Safe margins', 'safe'))),
    h('section', { class: 'pn-sec form' }, h('h3', null, 'Playback'), row('Quality', F.select({ label: 'Preview quality while playing', value: prefs.quality, options: [{ value: 'auto', label: 'Adjust to this PC' }, { value: 'full', label: 'Full' }, { value: 'half', label: 'Half' }, { value: 'quarter', label: 'Quarter' }], onchange: (v) => setPref('quality', v) }))),
    h('section', { class: 'pn-sec form' }, h('h3', null, 'Project file'), where, h('p', { class: 'fine' }, 'Saved after every change.'), h('div', { class: 'row' }, button('Keyboard shortcuts', cheatSheet, { icon: 'keyboard' }))))];
}
