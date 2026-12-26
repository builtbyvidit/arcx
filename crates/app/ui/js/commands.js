import * as act from './actions.js';
import { credits } from './stock.js';
import { dialog } from './float.js';
import { exportDialog } from './export.js';
import { chooseFiles } from './library.js';
import * as player from './player.js';
import { fullscreen } from './preview.js';
import { S, emit, fps, prefs, redo, select, setPref, undo } from './store.js';
import * as tl from './timeline.js';
import { KIND_ICON, base, clock, fill, h, icon, parseTime, timecode, typing } from './util.js';

// keys: "ctrl+shift+z" style; the first is the one shown.
const C = (id, group, title, keys, run, o = {}) => ({ id, group, title, keys: [].concat(keys || []), run, ...o });
const go = (t) => { player.seek(t); emit('time', 'show'); };
const next = (dir) => { const c = act.selectNext(dir); if (c) { tl.reveal(c); go(c.start + 1e-3); } };
/** The nearest cut before or after the playhead. */
const cutAt = (dir) => { const all = [0, S.length, ...S.project.tracks.flatMap((t) => t.clips.flatMap((c) => [c.start, c.start + c.duration]))].filter((t) => (dir > 0 ? t > S.time + 1e-3 : t < S.time - 1e-3)); if (all.length) go(dir > 0 ? Math.min(...all) : Math.max(...all)); };

export const COMMANDS = [
  C('play', 'Playback', 'Play or pause', ['space'], player.toggle),
  C('reverse', 'Playback', 'Play backwards, again for faster', 'j', () => player.shuttle(-1)),
  C('stop', 'Playback', 'Stop', 'k', player.pause),
  C('fast', 'Playback', 'Play forwards, again for faster', 'l', () => player.shuttle(1)),
  C('back', 'Playback', 'Back one frame', 'arrowleft', () => player.seek(S.time - 1 / fps()), { repeat: true }),
  C('forward', 'Playback', 'Forward one frame', 'arrowright', () => player.seek(S.time + 1 / fps()), { repeat: true }),
  C('back10', 'Playback', 'Back one second', 'shift+arrowleft', () => player.seek(S.time - 1), { repeat: true }),
  C('forward10', 'Playback', 'Forward one second', 'shift+arrowright', () => player.seek(S.time + 1), { repeat: true }),
  C('prevCut', 'Playback', 'Previous cut', 'arrowup', () => cutAt(-1), { repeat: true }),
  C('nextCut', 'Playback', 'Next cut', 'arrowdown', () => cutAt(1), { repeat: true }),
  C('home', 'Playback', 'Go to start', 'home', () => go(0)),
  C('endkey', 'Playback', 'Go to end', 'end', () => go(S.length)),
  C('fullscreen', 'Playback', 'Full screen preview', 'f', fullscreen),

  C('split', 'Editing', 'Split at the playhead', ['s', 'ctrl+b'], act.split),
  C('trimStart', 'Editing', 'Trim start to playhead', 'q', () => act.trimTo('start')),
  C('trimEnd', 'Editing', 'Trim end to playhead', 'w', () => act.trimTo('end')),
  C('delete', 'Editing', 'Delete', ['delete', 'backspace'], () => act.remove()),
  C('rippleDelete', 'Editing', 'Delete and close the gap', ['shift+delete', 'shift+backspace'], () => act.remove(true)),
  C('undo', 'Editing', 'Undo', 'ctrl+z', undo, { repeat: true }),
  C('redo', 'Editing', 'Redo', ['ctrl+shift+z', 'ctrl+y'], redo, { repeat: true }),
  C('cut', 'Editing', 'Cut', 'ctrl+x', act.cut),
  C('copy', 'Editing', 'Copy', 'ctrl+c', act.copy),
  C('paste', 'Editing', 'Paste at the playhead', 'ctrl+v', () => act.paste()),
  C('duplicate', 'Editing', 'Duplicate', 'ctrl+d', act.duplicate),
  C('nudgeL', 'Editing', 'Move clip one frame earlier', 'alt+arrowleft', () => act.nudge(-1 / fps()), { repeat: true }),
  C('nudgeR', 'Editing', 'Move clip one frame later', 'alt+arrowright', () => act.nudge(1 / fps()), { repeat: true }),

  C('selectAll', 'Selecting', 'Select everything', 'ctrl+a', () => select(S.project.tracks.filter((t) => !t.locked).flatMap((t) => t.clips.map((c) => c.id)))),
  C('selectNone', 'Selecting', 'Clear the selection', 'escape', () => select([])),
  C('nextClip', 'Selecting', 'Next clip', ']', () => next(1), { repeat: true }),
  C('prevClip', 'Selecting', 'Previous clip', '[', () => next(-1), { repeat: true }),

  C('zoomIn', 'Timeline', 'Zoom in', ['=', 'ctrl+='], () => tl.zoomBy(1.5), { repeat: true }),
  C('zoomOut', 'Timeline', 'Zoom out', ['-', 'ctrl+-'], () => tl.zoomBy(1 / 1.5), { repeat: true }),
  C('fit', 'Timeline', 'Show the whole project', 'shift+z', tl.fit),
  C('snap', 'Timeline', 'Snapping on or off', 'n', () => setPref('snap', !prefs.snap)),
  C('ripple', 'Timeline', 'Ripple edits on or off', 'r', () => setPref('ripple', !prefs.ripple)),
  C('addTrack', 'Timeline', 'Add track', null, () => act.addTrack()),
  C('addCamera', 'Timeline', 'Add camera move', null, () => act.place({ type: 'camera', start: S.time, duration: 4 })),
  C('addAdjust', 'Timeline', 'Add adjustment layer', null, () => act.place({ type: 'adjust', start: S.time, duration: 4 })),

  C('palette', 'Windows', 'Find anything', 'ctrl+k', () => palette(), { inside: true }),
  C('shortcuts', 'Windows', 'Keyboard shortcuts', ['?', 'shift+?'], () => cheatSheet()),
  C('import', 'Windows', 'Add files', 'ctrl+i', chooseFiles),
  C('export', 'Windows', 'Export', 'ctrl+e', exportDialog),
  C('assistant', 'Windows', 'Ask the assistant', 'ctrl+j', () => emit('ask'), { inside: true }),
  ...[['media', 'Media'], ['stock', 'Stock'], ['text', 'Text'], ['captions', 'Captions'], ['audio', 'Audio'], ['elements', 'Elements'], ['effects', 'Effects'], ['templates', 'Templates'], ['skills', 'Skills'], ['settings', 'Settings']]
    .map(([id, name], i) => C('panel-' + id, 'Windows', `Open ${name}`, String((i + 1) % 10), () => emit('panel', id))),
  C('credits', 'Project', 'Copy credits', null, credits),
  C('light', 'Project', 'Use the light theme', null, () => setPref('theme', 'light')),
  C('dark', 'Project', 'Use the dark theme', null, () => setPref('theme', 'dark')),
];
const byKey = new Map(COMMANDS.flatMap((c) => c.keys.map((k) => [k, c])));

const NAMES = { arrowleft: '←', arrowright: '→', arrowup: '↑', arrowdown: '↓', delete: 'Del', escape: 'Esc', backspace: 'Backspace', space: 'Space', ctrl: 'Ctrl', shift: 'Shift', alt: 'Alt', home: 'Home', end: 'End', '-': '−', '=': '+' };
export const pretty = (k) => (k ? k.split('+').filter(Boolean).map((p) => NAMES[p] || p.toUpperCase()).join('+') : '');
export const keysOf = (id) => pretty(COMMANDS.find((c) => c.id === id)?.keys[0]);

export function listen() {
  addEventListener('keydown', (e) => {
    if (e.defaultPrevented || e.isComposing) return;
    let k = e.key === ' ' ? 'space' : e.key.toLowerCase();
    if (k === '+') k = '=';
    const id = (e.ctrlKey || e.metaKey ? 'ctrl+' : '') + (e.altKey ? 'alt+' : '') + (e.shiftKey && k !== '?' && k !== '=' ? 'shift+' : '') + k;
    const c = byKey.get(id);
    if (!c) return;
    const t = e.target;
    if (typing(t) && !c.inside) return;
    // Buttons and sliders keep the keys they already answer to.
    if ((k === 'space' && t.closest?.('button:not(.ib), summary, [role="checkbox"], [role="switch"], [role="radio"]')) || (/^arrow/.test(k) && !e.altKey && t.matches?.('input[type=range]'))) return;
    if (e.repeat && !c.repeat) return e.preventDefault();
    e.preventDefault();
    c.run();
  });
}

/* ---- Command palette ------------------------------------------------------------------------ */
export function palette() {
  if (document.querySelector('dialog.palette')) return;
  const input = h('input', { type: 'text', class: 'pal-in', placeholder: 'Find a command, clip, file or time', role: 'combobox', 'aria-expanded': 'true', 'aria-controls': 'pal-list', 'aria-label': 'Find anything', autocomplete: 'off', spellcheck: 'false', 'data-focus': true });
  const list = h('div', { class: 'pal-list', id: 'pal-list', role: 'listbox', 'aria-label': 'Results' });
  const d = dialog({ title: 'Find anything', bare: true, class: 'palette', body: h('div', null, h('div', { class: 'pal-top' }, icon('search'), input), list) });
  let rows = [], at = 0;

  const all = [
    ...COMMANDS.filter((c) => c.id !== 'palette').map((c) => ({ title: c.title, group: c.group, keys: pretty(c.keys[0]), run: c.run, w: 2 })),
    ...S.project.tracks.flatMap((t) => t.clips.map((c) => ({ title: act.clipName(c), group: 'Clips', icon: KIND_ICON[c.type], note: clock(c.start), run: () => { select(c.id); tl.reveal(c); go(c.start); }, w: 0 }))),
    ...S.media.map((m) => ({ title: base(m.src), group: 'Files', icon: KIND_ICON[m.kind], note: 'Add', run: () => act.place(act.mediaClip(m)), w: 0 })),
    ...S.schema.captionStyles.map((s) => ({ title: `Caption style ${s.name}`, group: 'Captions', icon: 'captions', note: s.about, run: () => { const ids = S.project.tracks.flatMap((t) => t.clips.filter((c) => c.type === 'captions').map((c) => c.id)); if (ids.length) act.setProp('style', s.id, ids); else emit('panel', 'captions'); }, w: 0 })),
  ];
  /** Every typed word must start a word of the title; the whole phrase in order ranks first. */
  const score = (item, words, q) => {
    const s = item.title.toLowerCase();
    let n = item.w;
    if (s.startsWith(q)) n += 10; else if (s.includes(q)) n += 5;
    for (const w of words) { const i = s.indexOf(w); if (i < 0) return item.group.toLowerCase().startsWith(w) ? n : -1; n += i === 0 || s[i - 1] === ' ' ? 3 : 1; }
    return n;
  };
  function draw() {
    const q = input.value.trim().toLowerCase(), words = q.split(/\s+/);
    let hits = q ? all.map((x) => [score(x, words, q), x]).filter(([n]) => n >= 0).sort((a, b) => b[0] - a[0]).slice(0, 40).map(([, x]) => x)
      : ['split', 'import', 'export', 'panel-captions', 'panel-stock', 'assistant', 'fit', 'shortcuts'].map((id) => all[COMMANDS.filter((c) => c.id !== 'palette').findIndex((c) => c.id === id)]);
    const t = /\d/.test(q) ? parseTime(q, fps()) : null;
    if (t != null && t <= S.length) hits = [{ title: `Go to ${timecode(t, fps())}`, group: 'Time', icon: 'play', run: () => go(t) }, ...hits];
    at = 0;
    rows = [];
    fill(list, hits.length ? hits.map((x, i) => {
      const row = h('div', { class: 'pal-row', role: 'option', id: 'pal-' + i, onpointermove: () => move(i), onclick: () => choose(x) }, x.icon ? icon(x.icon, 16) : h('span', { class: 'pal-dot' }), h('span', { class: 'pal-name' }, x.title), h('span', { class: 'pal-note' }, x.note || (q ? x.group : '')), x.keys && h('kbd', null, x.keys));
      rows.push([row, x]);
      return row;
    }) : h('div', { class: 'blank' }, h('p', null, `Nothing matches “${input.value}”.`)));
    move(0);
  }
  function move(i) {
    if (!rows.length) return;
    rows[at]?.[0].setAttribute('aria-selected', 'false');
    at = (i + rows.length) % rows.length;
    rows[at][0].setAttribute('aria-selected', 'true');
    rows[at][0].scrollIntoView({ block: 'nearest' });
    input.setAttribute('aria-activedescendant', 'pal-' + at);
  }
  const choose = (x) => { d.close(); x.run(); };
  input.addEventListener('input', draw);
  input.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowDown') { e.preventDefault(); move(at + 1); }
    if (e.key === 'ArrowUp') { e.preventDefault(); move(at - 1); }
    if (e.key === 'Enter' && rows[at]) { e.preventDefault(); choose(rows[at][1]); }
    if (e.key === 'k' && e.ctrlKey) { e.preventDefault(); d.close(); }
  });
  draw();
}

/* ---- Shortcuts ---------------------------------------------------------------------------------- */
const MOUSE = [['Ctrl+wheel', 'Zoom the timeline around the pointer'], ['Alt while dragging', 'Turn snapping off (or on)'], ['Ctrl while dragging', 'Ripple: insert, or push later clips'], ['Middle button', 'Pan the timeline'], ['Shift+click', 'Add to the selection'], ['Shift+drag a corner', 'Keep a shape’s proportions'], ['Drag a number', 'Change it; Shift is faster, Alt is finer']];
export function cheatSheet() {
  const groups = ['Playback', 'Editing', 'Selecting', 'Timeline', 'Windows'];
  dialog({ title: 'Keyboard shortcuts', class: 'dlg-keys', body: h('div', { class: 'dlg-body keys', tabindex: 0, 'data-focus': true }, groups.map((g) => h('section', null, h('h3', null, g), h('dl', null, COMMANDS.filter((c) => c.group === g && c.keys.length).map((c) => h('div', null, h('dt', null, c.title), h('dd', null, c.keys.slice(0, 2).map((k) => h('kbd', null, pretty(k))))))))),
    h('section', null, h('h3', null, 'Mouse'), h('dl', null, MOUSE.map(([k, t]) => h('div', null, h('dt', null, t), h('dd', null, h('kbd', null, k)))))) ) });
}
