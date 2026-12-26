import * as api from './api.js';
import * as F from './fields.js';
import { confirm, fail, menu, toast } from './float.js';
import { end } from './ops.js';
import { seek } from './player.js';
import { virtual } from './looks.js';
import { S, applySummary, edit, emit, on, run, select } from './store.js';
import { base, button, clock, copyText, fill, h, iconButton, plural, round } from './util.js';

let tab = 'text', want = null;
/** Opens the panel ready to caption one file. */
export const captionFile = (src) => { want = src; tab = 'make'; };

const captionClips = () => S.project.tracks.flatMap((t) => t.clips.filter((c) => c.type === 'captions')).sort((a, b) => a.start - b.start);
const current = () => captionClips().find((c) => S.selection.has(c.id)) || captionClips().find((c) => S.time >= c.start && S.time < end(c)) || captionClips()[0];

export function captionsPanel() {
  const body = h('div', { class: 'pn-scroll cap' });
  const tabs = F.segments({ label: 'Captions', value: tab, options: [['text', 'Transcript'], ['style', 'Style'], ['make', 'Create']].map(([value, label]) => ({ value, label })), onchange: (v) => { tab = v; draw(); } });
  let sig = '';
  function draw() {
    if (!S.project) return;
    const c = current();
    if (!c && tab !== 'make') tab = 'make';
    tabs.set(tab);
    [...tabs.children].slice(0, 2).forEach((b) => { b.disabled = !c; });
    body.dataset.tab = tab;
    ({ text: () => transcript(body, c), style: () => styles(body, c), make: () => create(body) })[tab]();
    sig = mark();
  }
  const mark = () => tab + (tab === 'make' ? !!current() : JSON.stringify([current()?.id, tab === 'text' && current()?.words, current()?.start]));
  on('project selection', () => { if (body.isConnected && mark() !== sig && !body.querySelector('.w input')) draw(); });
  on('time', () => { if (body.isConnected && tab === 'text') light(body); });
  body.redraw = draw;
  on('panel', (id) => { if (id === 'captions-style') { tab = 'style'; draw(); } });
  draw();
  return [h('div', { class: 'pn-tools' }, tabs, iconButton('more', 'Import and export subtitles', (e) => fileMenu(e.currentTarget), { size: 16 })), body];
}

/* ---- Transcript ------------------------------------------------------------------------ */
/** Lines break at sentence ends and pauses, so the text reads like prose. */
function lines(words) {
  const out = [];
  let line = [];
  words.forEach((w, i) => {
    line.push(i);
    const next = words[i + 1];
    if (!next || (/[.!?…]$/.test(w.w) && line.length > 2) || next.t - w.t - w.d > 0.8 || (line.length > 9 && /,$/.test(w.w)) || line.length > 23) { out.push(line); line = []; }
  });
  return out;
}

function transcript(body, clip) {
  if (!clip) return;
  const write = (words, label) => edit([{ op: 'set', id: clip.id, props: { words } }], label);
  const cur = () => captionClips().find((c) => c.id === clip.id) || clip;
  const word = (w, i) => {
    const b = h('span', { class: 'w' + (/^\*.*\*$/.test(w.w) ? ' hi' : ''), tabindex: i ? -1 : 0, role: 'button', data: { i } }, w.w.replace(/\*/g, ''));
    return b;
  };
  const list = h('div', { class: 'lines', role: 'group', 'aria-label': 'Transcript' }, lines(clip.words).map((l) => h('p', { class: 'line' }, h('span', { class: 'line-t' }, clock(clip.start + clip.words[l[0]].t)), h('span', { class: 'line-w' }, l.map((i) => [word(clip.words[i], i), ' '])))));

  const go = (n, focus = true) => { const b = list.querySelector(`[data-i="${n}"]`); if (b) { list.querySelector('.w[tabindex="0"]')?.setAttribute('tabindex', '-1'); b.tabIndex = 0; if (focus) b.focus(); } return b; };
  function change(b) {
    const i = +b.dataset.i, w = cur().words[i];
    const input = h('input', { value: w.w, 'aria-label': 'Word', spellcheck: 'true' });
    input.style.width = Math.max(3, w.w.length + 1) + 'ch';
    let done = false;
    const finish = (save, move) => {
      if (done) return; done = true;
      const v = input.value.trim(), words = cur().words;
      b.textContent = v || w.w;
      if (save && v !== w.w) {
        // Several words typed in one place share its time.
        const parts = v.split(/\s+/).filter(Boolean);
        const fresh = parts.map((p, n) => ({ t: round(w.t + (w.d * n) / parts.length), d: round(w.d / parts.length), w: p }));
        write([...words.slice(0, i), ...fresh, ...words.slice(i + 1)], v ? 'Correct caption' : 'Delete word');
        body.redraw();
      }
      if (move != null) { const n = body.querySelector(`[data-i="${i + move}"]`); if (n) { n.focus(); if (move) edit2(n); } }
    };
    input.addEventListener('input', () => { input.style.width = Math.max(3, input.value.length + 1) + 'ch'; });
    input.addEventListener('blur', () => finish(true));
    input.addEventListener('keydown', (e) => {
      e.stopPropagation();
      if (e.key === 'Enter') finish(true, 0);
      if (e.key === 'Escape') finish(false, 0);
      if (e.key === 'Tab') { e.preventDefault(); finish(true, e.shiftKey ? -1 : 1); }
    });
    b.replaceChildren(input);
    input.focus(); input.select();
  }
  const edit2 = (b) => body.querySelector('.lines').change(b);
  list.change = change;
  list.addEventListener('click', (e) => { const b = e.target.closest('.w'); if (!b || e.target.tagName === 'INPUT') return; go(b.dataset.i); seek(clip.start + cur().words[b.dataset.i].t + 0.02); });
  list.addEventListener('dblclick', (e) => { const b = e.target.closest('.w'); if (b && e.target.tagName !== 'INPUT') change(b); });
  list.addEventListener('contextmenu', (e) => {
    const b = e.target.closest('.w');
    if (!b) return;
    e.preventDefault();
    const i = +b.dataset.i, w = cur().words[i], hi = /^\*.*\*$/.test(w.w);
    menu([
      { label: 'Correct', keys: 'Enter', run: () => change(b) },
      { label: hi ? 'Remove emphasis' : 'Emphasise', run: () => { write(cur().words.map((x, n) => (n === i ? { ...x, w: hi ? x.w.slice(1, -1) : `*${x.w}*` } : x)), 'Emphasise word'); body.redraw(); } },
      { label: 'Delete word', keys: 'Del', danger: true, run: () => { write(cur().words.filter((_, n) => n !== i), 'Delete word'); body.redraw(); } },
    ], { x: e.clientX, y: e.clientY });
  });
  list.addEventListener('keydown', (e) => {
    const b = e.target.closest('.w');
    if (!b || e.target.tagName === 'INPUT') return;
    const i = +b.dataset.i;
    const stop = () => { e.preventDefault(); e.stopPropagation(); };
    if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') { stop(); const n = i + (e.key === 'ArrowRight' ? 1 : -1); if (go(n)) seek(clip.start + cur().words[n].t + 0.02); }
    else if (e.key === 'Enter' || e.key === 'F2') { stop(); change(b); }
    else if (e.key === 'Delete' || e.key === 'Backspace') { stop(); write(cur().words.filter((_, n) => n !== i), 'Delete word'); body.redraw(); body.querySelector(`[data-i="${Math.max(0, i - 1)}"]`)?.focus(); }
  });

  const all = captionClips();
  fill(body, h('div', { class: 'cap-head' },
    all.length > 1 ? F.select({ label: 'Captions clip', value: clip.id, options: all.map((c, n) => ({ value: c.id, label: c.name || `Captions ${n + 1}`, note: `${clock(c.start)} to ${clock(end(c))}` })), onchange: (id) => select(id) }) : h('span', { class: 'fine' }, plural(clip.words.length, 'word')),
    iconButton('copy', 'Copy the text', async () => { if (await copyText(plain(cur().words))) toast('Transcript copied.'); })),
  h('p', { class: 'fine lead' }, 'Click a word to go there. Double-click to correct it.'), list);
  light(body);
}

let lit = null;
function light(body) {
  const c = current();
  if (!c?.words) return;
  const t = S.time - c.start;
  let lo = 0, hi = c.words.length;
  while (lo < hi) { const m = (lo + hi) >> 1; c.words[m].t <= t ? (lo = m + 1) : (hi = m); }
  const w = c.words[lo - 1], el = w && t < w.t + w.d + 0.4 ? body.querySelector(`.w[data-i="${lo - 1}"]`) : null;
  if (el === lit) return;
  lit?.classList.remove('now');
  el?.classList.add('now');
  lit = el;
  if (el && S.playing) { const r = el.getBoundingClientRect(), b = body.getBoundingClientRect(); if (r.bottom > b.bottom - 30 || r.top < b.top) body.scrollTop += r.top - b.top - b.height / 3; }
}

/* ---- Subtitle files ------------------------------------------------------------------------- */
const plain = (words) => lines(words).map((l) => l.map((i) => words[i].w.replace(/\*/g, '')).join(' ')).join('\n');

async function save(format) {
  try {
    const a = h('a', { href: URL.createObjectURL(await api.download('/api/subtitles', { format })), download: `${(S.project.name || 'captions').replace(/[\\/:*?"<>|]+/g, '-')}.${format}` });
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  } catch (e) { fail(e); }
}
export const isSubtitles = (name) => /\.(srt|vtt)$/i.test(name);
export async function importSubtitles(file) {
  try {
    const old = new Set(captionClips().map((c) => c.id));
    applySummary(await api.sendText('/api/subtitles', { name: file.name }, await file.text()));
    const fresh = captionClips().find((c) => !old.has(c.id));
    if (fresh) select(fresh.id);
    tab = 'text';
    emit('panel', 'captions');
    toast(`Captions added from ${file.name}.`);
  } catch (e) { fail(e); }
}
function pickSubs() {
  const i = h('input', { type: 'file', accept: '.srt,.vtt,.json' });
  i.addEventListener('change', () => i.files[0] && importSubtitles(i.files[0]));
  i.click();
}
const fileMenu = (at) => menu([
  { label: 'Import subtitles', icon: 'upload', note: 'SRT, VTT or JSON', run: pickSubs }, '-',
  ...[['srt', 'Export SRT', 'For YouTube and most players'], ['vtt', 'Export VTT', 'For web pages'], ['txt', 'Export plain text', 'Words only']].map(([f, label, note]) => ({ label, note, icon: 'download', disabled: !captionClips().length, run: () => save(f) })),
], at, { align: 'end' });

/* ---- Looks: a design, a colour set and a typeface ------------------------------------------------ */
let looks = null, loading = null;
const loadLooks = () => (loading ||= api.get('/api/caption-looks').then((r) => { looks = r; looks.byId = new Map(r.looks.map((l) => [l.id, l])); return r; }, (e) => { loading = null; throw e; }));
/** The name shown for a style: a look or a plain design. */
export async function lookName(id) {
  const known = S.schema.captionStyles.find((s) => s.id === id);
  if (known) return known.name;
  try { return (await loadLooks()).byId.get(id)?.name || id; } catch { return id; }
}
const preview = (id) => api.url('/api/style-preview', { id });
const lookCell = (id, label, pick, now) => h('button', { type: 'button', class: 'style', role: 'option', 'aria-selected': String(id === now), data: { id }, onclick: () => pick(id) }, h('span', { class: 'style-pic' }), h('span', { class: 'one' }, label));
const wake = (el, id) => { const img = h('img', { src: preview(id), alt: '', draggable: 'false', onload: () => el.firstChild.classList.add('ready') }); el.firstChild.replaceChildren(img); };

function styles(body, clip) {
  if (!looks) {
    fill(body, h('div', { class: 'blank' }, h('p', null, 'Loading styles')));
    return loadLooks().then(() => tab === 'style' && body.redraw(), (e) => fill(body, h('div', { class: 'blank' }, h('p', null, e.message), button('Try again', () => styles(body, clip)))));
  }
  let now = clip.style || 'clean', query = '', shown = looks.looks;
  const part = () => looks.byId.get(now) || { base: now };
  const apply = (id) => { now = id; edit(captionClips().map((c) => ({ op: 'set', id: c.id, props: { style: id } })), 'Change caption style', 'caption-style'); show(); if (!clip.words.some((w) => Math.abs(S.time - clip.start - w.t) < 0.6)) seek(clip.start + (clip.words[2] || clip.words[0]).t + 0.05); };
  // Not every colour set and typeface exists for every design, so take the closest that does.
  const mix = (want) => {
    const w = { ...part(), ...want }, score = (l) => (l.palette === w.palette) * (want.palette ? 4 : 2) + (l.face === w.face) * (want.face ? 4 : 2);
    const best = looks.looks.filter((l) => l.base === w.base).sort((a, b) => score(b) - score(a))[0];
    apply(best && (w.palette || w.face) ? best.id : w.base);
  };
  const find = h('input', { type: 'search', class: 'field txt', placeholder: `Search ${looks.looks.length} styles`, 'aria-label': 'Search caption styles', oninput: () => { query = find.value.trim().toLowerCase(); body.scrollTop = 0; show(true); } });
  find.addEventListener('keydown', (e) => { if (e.key !== 'Escape') e.stopPropagation(); });
  const group = (label, cls, kids) => h('section', { class: 'pn-sec' }, h('h3', null, label), h('div', { class: cls, role: 'listbox', 'aria-label': label }, kids));
  const bases = looks.bases.map((b) => { const el = lookCell(b.id, b.name, (id) => mix({ base: id })); el.dataset.tip = b.about; wake(el, b.id); return el; });
  const palettes = looks.palettes.map((p) => h('button', { type: 'button', class: 'pal', role: 'option', data: { id: p.id }, 'data-tip': p.name, 'aria-label': p.name, onclick: () => mix({ palette: p.id }) }, p.colors.slice(0, 4).map((c) => h('i', { style: { background: c } }))));
  const faces = looks.faces.map((f) => h('button', { type: 'button', class: 'face', role: 'option', data: { id: f.id }, style: { fontFamily: f.font ? `"${f.font.replace(/["\\]/g, '')}"` : null }, onclick: () => mix({ face: f.id }) }, f.name));
  const pick = h('div', null, group('Design', 'styles row-scroll', bases), group('Colours', 'pals', palettes), group('Typeface', 'faces', faces));
  const count = h('h3', { class: 'count' }), grid = virtual(body, { min: 118, rowH: 98, make: (l) => lookCell(l.id, l.name, apply, now), wake: (el, l) => wake(el, l.id) });
  const name = (list, id) => (list.find((x) => x.id === id)?.name || '').toLowerCase();
  function show(filter) {
    const p = part(), on2 = (list, id) => list.forEach((el) => el.setAttribute('aria-selected', String(el.dataset.id === id)));
    on2(bases, p.base); on2(palettes, p.palette); on2(faces, p.face); on2([...grid.children], now);
    if (!filter) return;
    pick.hidden = !!query;
    const terms = query.split(/\s+/);
    const list = shown = query ? looks.looks.filter((l) => { const s = `${l.name} ${name(looks.bases, l.base)} ${name(looks.palettes, l.palette)} ${name(looks.faces, l.face)}`.toLowerCase(); return terms.every((t) => s.includes(t)); }) : looks.looks;
    count.textContent = !query ? 'All styles' : list.length ? plural(list.length, 'style') : 'No style matches that';
    grid.set(list);
  }
  fill(body, h('div', { class: 'pn-tools flat' }, find, iconButton('shuffle', 'Surprise me', () => { const l = shown[Math.floor(Math.random() * shown.length)] || looks.looks[0]; apply(l.id); toast(l.name); })), pick, count, grid);
  show(true);
}

/* ---- Making captions -------------------------------------------------------------------------------- */
let speech = null, engine = '', model = '', language = '', style = 'clean', src = '';
const LANGS = [['', 'Detect'], ['en', 'English'], ['es', 'Spanish'], ['fr', 'French'], ['de', 'German'], ['hi', 'Hindi'], ['pt', 'Portuguese'], ['it', 'Italian'], ['ja', 'Japanese'], ['ko', 'Korean'], ['zh', 'Chinese'], ['ar', 'Arabic'], ['ru', 'Russian']];
async function create(body) {
  if (!speech) {
    fill(body, h('div', { class: 'blank' }, h('p', null, 'Looking for speech engines')));
    try { speech = await api.get('/api/speech'); } catch (e) { return fill(body, h('div', { class: 'blank' }, h('p', null, e.message), button('Try again', () => create(body)))); }
    if (tab !== 'make') return;
  }
  const spoken = S.media.filter((m) => m.kind === 'video' || m.kind === 'audio');
  if (want) { src = want; want = null; }
  const inUse = S.project.tracks.flatMap((t) => t.clips.map((c) => ({ ...c, on: t.name }))).filter((c) => c.type === 'video' || c.type === 'audio');
  if (!spoken.some((m) => m.src === src)) src = (inUse.find((c) => c.on === 'Voice') || inUse.find((c) => c.type === 'video') || inUse[0])?.src || spoken[0]?.src || '';
  if (!spoken.length) return fill(body, h('div', { class: 'blank' }, h('i', { class: 'stroke' }), h('p', null, 'Add a video or recording first'), button('Import', () => emit('import'), { icon: 'upload' }), button('Import subtitles', pickSubs, { class: 'plain' })));
  const ready = (e) => e.installed && e.models.some((m) => m.installed);
  const e = speech.engines.find((x) => x.id === engine) || speech.engines.find(ready) || speech.engines.find((x) => x.installed) || speech.engines[0];
  engine = e?.id;
  const m = e?.models.find((x) => x.id === model) || e?.models.find((x) => x.installed) || e?.models[0];
  model = m?.id;
  const again = () => create(body);
  const row = (l, ...c) => h('div', { class: 'row' }, h('span', { class: 'lab' }, l), c);
  const status = h('div', { class: 'job-line', hidden: true }, h('span', { class: 'fine' }), h('progress', { max: 1, 'aria-label': 'Progress' }));
  const go = button('Make captions', start, { class: 'primary wide', disabled: !e?.installed || !m });

  async function start() {
    let allowDownload = false;
    if (!m.installed) {
      allowDownload = await confirm({ title: 'Download a speech model?', ok: `Download ${size(m)}`,
        text: `“${m.name}” for ${e.name} is not on this PC yet. It is a one-time download of about ${size(m)} and is kept for next time.`,
        detail: h('p', { class: 'fine' }, e.offline ? 'Your recording is transcribed on this PC and is not sent anywhere.' : 'This engine sends the recording to an online service.') });
      if (!allowDownload) return;
    }
    go.disabled = true; status.hidden = false;
    try {
      await run('/api/transcribe', { src, engine, model, language: language || null, allowDownload, style, track: 'Captions' }, { label: `Captions for ${base(src)}`, progress: (j) => { status.firstChild.textContent = j.message || 'Listening'; status.lastChild.value = j.progress || 0; } });
      speech = null; tab = 'text';
      if (body.isConnected) body.redraw();
    } catch (err) { fail(err); go.disabled = false; status.hidden = true; }
  }
  fill(body, h('div', { class: 'form' },
    row('Listen to', F.select({ label: 'Recording', value: src, options: spoken.map((x) => ({ value: x.src, label: base(x.src), note: clock(x.duration) })), onchange: (v) => { src = v; } })),
    row('Language', F.select({ label: 'Language', value: language, options: LANGS.map(([value, label]) => ({ value, label })), onchange: (v) => { language = v; } })),
    row('Engine', F.select({ label: 'Engine', value: engine, options: speech.engines.map((x) => ({ value: x.id, label: x.name, note: x.installed ? x.about : 'Not set up' })), onchange: (v) => { engine = v; model = ''; again(); } })),
    e && !e.installed ? h('div', { class: 'callout' }, h('p', null, e.about), h('p', { class: 'fine' }, e.setup))
      : h('div', { class: 'models', role: 'radiogroup', 'aria-label': 'Model' }, e.models.map((x) => h('button', { type: 'button', class: 'model', role: 'radio', 'aria-checked': String(x.id === model), onclick: () => { model = x.id; again(); } },
        h('b', null, x.name), h('small', null, x.about), h('span', { class: x.installed ? 'have' : 'need' }, x.installed ? 'On this PC' : size(x))))),
    h('div', { class: 'cap-style' }, h('span', { class: 'lab' }, 'Style'), h('div', { class: 'styles row-scroll', role: 'listbox', 'aria-label': 'Style' }, S.schema.captionStyles.map((s) => { const el = lookCell(s.id, s.name, (id) => { style = id; for (const x of el.parentElement.children) x.setAttribute('aria-selected', String(x === el)); }, style); wake(el, s.id); return el; }))),
    go, status, button('Import subtitles instead', pickSubs, { class: 'plain wide' })));
}
const size = (m) => (m.megabytes >= 1000 ? (m.megabytes / 1000).toFixed(1) + ' GB' : m.megabytes + ' MB');
