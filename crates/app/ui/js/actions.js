// What a person can do to the project, shared by the timeline, preview,
// inspector, menus and shortcuts. Each action is one undo step.
import { sample } from './ease.js';
import { toast } from './float.js';
import { apply, end, find, freshId, hasSound, isMedia } from './ops.js';
import { S, clipsAt, edit, fps, gesture, mediaOf, only, prefs, select, selected } from './store.js';
import { base, plural, round, title } from './util.js';

/* ---- Naming --------------------------------------------------------------- */
export function clipName(c) {
  if (c.name) return c.name;
  if (c.type === 'text') return (c.text || 'Text').replace(/\*/g, '').replace(/\s+/g, ' ');
  if (isMedia(c)) return base(c.src);
  if (c.type === 'captions') return (c.words || []).slice(0, 8).map((w) => w.w).join(' ') || 'Captions';
  if (c.type === 'shape') return title(c.shape || 'rect').replace('Rect', 'Rectangle');
  if (c.type === 'chart') return title(c.chart || 'bar') + ' chart';
  if (c.type === 'camera') return 'Camera';
  if (c.type === 'adjust') return 'Adjustment';
  if (c.type === 'number') return `${c.prefix || ''}${c.to ?? ''}${c.suffix || ''}`;
  return title(c.type);
}

export const isAudioTrack = (t) => t.clips.length > 0 && t.clips.every((c) => c.type === 'audio');

export function trackName(t) {
  if (t.name) return t.name;
  const kinds = new Set(t.clips.map((c) => c.type));
  if (!kinds.size) return 'Empty track';
  if (kinds.has('video') || kinds.has('image')) return 'Video';
  if (kinds.size > 1) return 'Graphics';
  return { text: 'Text', audio: 'Audio', captions: 'Captions', shape: 'Shapes', chart: 'Charts', number: 'Numbers', camera: 'Camera', adjust: 'Adjustment' }[[...kinds][0]];
}

/** Sound sits with sound, pictures with pictures. */
export const accepts = (track, clip) => !track.locked && (!track.clips.length || isAudioTrack(track) === (clip.type === 'audio'));
export const isFree = (track, a, b, skip = new Set()) => track.clips.every((c) => skip.has(c.id) || c.start >= b - 1e-4 || end(c) <= a + 1e-4);

/* ---- Placing new clips ------------------------------------------------------ */
/** Where a new clip goes when no track was pointed at. */
function home(clip) {
  const tracks = S.project.tracks, a = clip.start, b = end(clip);
  const family = (t) => t.clips.some((c) => c.type === clip.type || (isVisualMedia(c) && isVisualMedia(clip)));
  const want = clip.track && tracks.find((t) => t.name === clip.track && accepts(t, clip) && isFree(t, a, b));
  if (want) return { id: want.id };
  const audio = clip.type === 'audio';
  const pool = tracks.filter((t) => accepts(t, clip) && isFree(t, a, b) && !(t.name === 'Voice' && clip.track !== 'Voice'));
  const hit = (audio ? pool.filter(family) : pool.filter(family).reverse())[0] || pool.find((t) => !t.clips.length);
  if (hit) return { id: hit.id };
  let index = audio ? 0 : tracks.length;
  if (!audio && clip.type !== 'captions') while (index > 0 && tracks[index - 1].clips.some((c) => c.type === 'captions')) index--;
  if (isVisualMedia(clip)) { let i = -1; tracks.forEach((t, n) => { if (t.clips.some(isVisualMedia)) i = n; }); if (i >= 0) index = i + 1; }
  return { index };
}
const isVisualMedia = (c) => c.type === 'video' || c.type === 'image';

/** Adds clips. Each may carry `track` as a wished-for track name. */
export function place(clips, { track, index, label } = {}) {
  let p = S.project;
  const ops = [], ids = [];
  const push = (...more) => { ops.push(...more); p = apply(p, more); };
  for (let clip of [].concat(clips)) {
    const wish = clip.track;
    let to = track ? { id: track } : index != null ? { index } : home(clip);
    if (to.id && !isFree(p.tracks.find((t) => t.id === to.id), clip.start, end(clip))) to = { index: p.tracks.findIndex((t) => t.id === to.id) + 1 };
    if (!to.id) {
      to.id = freshId(p, 'track');
      push({ op: 'addTrack', id: to.id, index: to.index, name: wish });
      if (track || index != null) { track = to.id; index = null; }
    }
    clip = { ...clip, id: freshId(p, clip.type) };
    delete clip.track;
    push({ op: 'add', track: to.id, clip });
    ids.push(clip.id);
  }
  edit(ops, label || `Add ${ids.length > 1 ? plural(ids.length, 'clip') : clipName([].concat(clips)[0])}`);
  select(ids);
  return ids;
}

export function mediaClip(m, start = S.time) {
  const clip = { type: m.kind, src: m.src, start, duration: round(m.kind === 'image' ? 4 : m.duration || 4) };
  if (m.track) clip.track = m.track;
  return clip;
}

/* ---- Editing the selection ------------------------------------------------------ */
const open = () => selected().filter((f) => !f.track.locked);

/** The clips an edit at the playhead means: the selected ones under it, or all of them. */
function targets() {
  const at = clipsAt(S.time);
  const sel = at.filter((x) => S.selection.has(x.clip.id));
  return sel.length ? sel : S.selection.size ? [] : at;
}

export function split() {
  const list = targets().length ? targets() : clipsAt(S.time);
  if (!list.length) return toast('Move the playhead over a clip to split it.');
  edit(list.map((x) => ({ op: 'split', id: x.clip.id, t: S.time })), list.length > 1 ? `Split ${plural(list.length, 'clip')}` : 'Split clip');
}

/** Cuts away what is before (or after) the playhead. */
export function trimTo(side) {
  const list = targets();
  if (!list.length) return toast(`Move the playhead over a clip to trim its ${side}.`);
  const ops = [];
  for (const { clip, track } of list) {
    ops.push({ op: 'trim', id: clip.id, start: side === 'start' ? S.time : clip.start, end: side === 'end' ? S.time : end(clip) });
    if (prefs.ripple) ops.push(...rippleAfter(track, clip, side === 'start' ? S.time - clip.start : end(clip) - S.time, side === 'start'));
  }
  edit(ops, side === 'start' ? 'Trim start to playhead' : 'Trim end to playhead');
}

/** Closes `gap` seconds left behind on a track; `self` also moves the clip back. */
export function rippleAfter(track, clip, gap, self) {
  const ops = [];
  if (self) ops.push({ op: 'move', id: clip.id, start: clip.start });
  for (const c of track.clips) if (c.start >= end(clip) - 1e-4) ops.push({ op: 'move', id: c.id, start: Math.max(0, c.start - gap) });
  return ops;
}

export function remove(ripple = prefs.ripple) {
  if (S.key) return removeKey(S.key);
  const list = open();
  if (!list.length) return S.selection.size && toast('That track is locked.');
  edit([{ op: 'remove', ids: list.map((f) => f.clip.id), ripple }], ripple ? 'Delete and close gap' : list.length > 1 ? `Delete ${plural(list.length, 'clip')}` : `Delete ${clipName(list[0].clip)}`);
}

let board = [];
export function copy() {
  const list = selected();
  if (!list.length) return;
  const first = Math.min(...list.map((f) => f.clip.start));
  board = list.map((f) => ({ clip: structuredClone(f.clip), offset: f.clip.start - first, track: f.track.id }));
  return board.length;
}
export function cut() { if (copy()) remove(false); }
export const canPaste = () => board.length > 0;

export function paste(at = S.time) {
  if (!board.length) return;
  drop(board.map((b) => ({ ...b, start: at + b.offset })), board.length > 1 ? `Paste ${plural(board.length, 'clip')}` : 'Paste clip');
}
export function duplicate() {
  const list = selected();
  if (!list.length) return;
  const a = Math.min(...list.map((f) => f.clip.start)), b = Math.max(...list.map((f) => end(f.clip)));
  drop(list.map((f) => ({ clip: f.clip, track: f.track.id, start: f.clip.start + b - a })), 'Duplicate');
}

/** Puts copies on their own track when there is room, otherwise on a new one above. */
function drop(items, label) {
  let p = S.project;
  const ops = [], ids = [], made = new Map();
  const push = (op) => { ops.push(op); p = apply(p, [op]); };
  for (const it of items) {
    let t = p.tracks.find((x) => x.id === (made.get(it.track) || it.track));
    const a = it.start, b = a + it.clip.duration;
    if (!t || t.locked || !isFree(t, a, b)) {
      const index = t ? p.tracks.indexOf(t) + 1 : p.tracks.length;
      const id = freshId(p, 'track');
      push({ op: 'addTrack', id, index, name: t?.name });
      made.set(it.track, id);
      t = p.tracks[index];
    }
    const clip = { ...it.clip, start: round(a, 4), id: freshId(p, it.clip.type) };
    push({ op: 'add', track: t.id, clip });
    ids.push(clip.id);
  }
  edit(ops, label);
  select(ids);
}

export function nudge(by) {
  const list = open();
  if (!list.length) return;
  by = Math.max(by, -Math.min(...list.map((f) => f.clip.start)));
  if (by) edit(list.map((f) => ({ op: 'move', id: f.clip.id, start: round(f.clip.start + by, 6) })), 'Move clip', 'nudge');
}

export function selectNext(dir) {
  const all = S.project.tracks.flatMap((t) => t.clips).sort((a, b) => a.start - b.start);
  if (!all.length) return;
  const cur = only()?.clip;
  const i = cur ? all.findIndex((c) => c.id === cur.id) + dir : dir > 0 ? all.findIndex((c) => end(c) > S.time) : all.length - 1;
  select(all[(i + all.length) % all.length].id);
  return all[(i + all.length) % all.length];
}

/** Whether another clip ends where this one starts, which a transition needs. */
export const trackTouch = (clip) => S.project.tracks.some((t) => t.clips.includes(clip) && t.clips.some((c) => c !== clip && Math.abs(end(c) - clip.start) < 0.021));

/* ---- Tracks ------------------------------------------------------------------------ */
export const setTrack = (t, props, label) => edit([{ op: 'setTrack', id: t.id, props }], label);
export const toggleTrack = (t, k) => setTrack(t, { [k]: !t[k] || null }, {
  muted: t.muted ? 'Unmute track' : 'Mute track', hidden: t.hidden ? 'Show track' : 'Hide track', locked: t.locked ? 'Unlock track' : 'Lock track',
}[k]);
export function moveTrack(t, index) {
  if (S.project.tracks.indexOf(t) !== index) edit([{ op: 'moveTrack', id: t.id, index }], 'Reorder tracks');
}
export const addTrack = (index = S.project.tracks.length) => edit([{ op: 'addTrack', index }], 'Add track');

/* ---- Properties ------------------------------------------------------------------------ */
export const field = (name) => S.schema.fields.find((f) => f.name === name);
export const applies = (f, kind) => (f.on?.length ? f.on.includes(kind) : kind !== 'audio');
/** What a percentage of this property refers to. */
export const whole = (name) => (/^(y|h|focusY)$/.test(name) ? S.project.height : S.project.width);
export const local = (clip, t = S.time) => Math.min(clip.duration, Math.max(0, t - clip.start));
export const valueOf = (clip, name) => sample(clip, name, local(clip), whole(name));
export const near = () => 0.5 / fps();
export const keyAt = (clip, name, t = local(clip)) => clip.keys?.[name]?.findIndex((k) => Math.abs(k.t - t) < near()) ?? -1;

/** Properties that write one value: at the playhead's keyframe if the property is animated. */
export function propsFor(clip, name, value) {
  const keys = clip.keys?.[name];
  if (!keys) return { [name]: value };
  const t = round(local(clip), 4), i = keyAt(clip, name);
  const list = i >= 0 ? keys.map((k, n) => (n === i ? { ...k, v: value } : k)) : [...keys, { t, v: value }].sort((a, b) => a.t - b.t);
  return { keys: { ...clip.keys, [name]: list } };
}

/** Merges several `propsFor` results for one clip. */
export function manyProps(clip, values) {
  let c = clip;
  const props = {};
  for (const n in values) { const p = propsFor(c, n, values[n]); Object.assign(props, p); c = { ...c, ...p }; }
  return props;
}

const opsFor = (name, value, ids) => ids.map((id) => find(S.project, id)).filter((f) => f && !f.track.locked && (['name', 'hidden'].includes(name) || applies(field(name) || {}, f.clip.type)))
  .map((f) => ({ op: 'set', id: f.clip.id, props: value === null ? { [name]: null } : propsFor(f.clip, name, value) }));

let g = null, gName = '';
/** Live change while a control is dragged; finish with `setProp`. */
export function previewProp(name, value, ids = [...S.selection]) {
  if (!g || gName !== name) { g?.commit(); g = gesture('Change ' + label(name).toLowerCase(), true); gName = name; }
  g.update(opsFor(name, value, ids));
}
export function setProp(name, value, ids = [...S.selection]) {
  if (g) { g.update(opsFor(name, value, ids)); g.commit(); g = null; return; }
  edit(opsFor(name, value, ids), 'Change ' + label(name).toLowerCase());
}
export function cancelProp() { g?.cancel(); g = null; }

const LABELS = {
  x: 'X', y: 'Y', w: 'Width', h: 'Height', blend: 'Blend', enter: 'Entrance', exit: 'Exit', size: 'Size', align: 'Align', lineHeight: 'Line height', tracking: 'Spacing',
  uppercase: 'Capitals', strokeWidth: 'Outline width', stroke: 'Outline', fill: 'Colour', background: 'Box', radius: 'Corners', src: 'File', focusX: 'Focus X', focusY: 'Focus Y',
  trim: 'Skip start', fadeIn: 'Fade in', fadeOut: 'Fade out', duck: 'Dip under speech', maxWords: 'Words at once', to: 'Counts to', from: 'Counts from', draw: 'Drawn', style: 'Style', tiltX: 'Tilt X', tiltY: 'Tilt Y', z: 'Depth', extrude: 'Thickness', extrudeColor: 'Side colour', mix: 'Strength', filter: 'Filter', effects: 'Effects', keyRange: 'Range', lut: 'Colour table', key: 'Green screen',
};
export const label = (name) => LABELS[name] || title(name);

export function toggleKey(name) {
  const f = only();
  if (!f || f.track.locked) return;
  const { clip } = f, i = keyAt(clip, name), keys = { ...clip.keys };
  if (i >= 0) {
    const last = keys[name].length === 1, v = keys[name][i].v;
    if (last) delete keys[name]; else keys[name] = keys[name].filter((_, n) => n !== i);
    edit([{ op: 'set', id: clip.id, props: { keys: Object.keys(keys).length ? keys : null, ...(last ? { [name]: v } : {}) } }], 'Remove keyframe');
  } else {
    const v = valueOf(clip, name) ?? DEFAULTS[name] ?? field(name)?.default ?? 0;
    keys[name] = [...(keys[name] || []), { t: round(local(clip), 4), v }].sort((a, b) => a.t - b.t);
    edit([{ op: 'set', id: clip.id, props: { keys } }], 'Add keyframe');
  }
}

/** key: {id, name, i} */
export function setKey(key, change, live) {
  const f = find(S.project, key.id);
  if (!f?.clip.keys?.[key.name]) return;
  const list = f.clip.keys[key.name].map((k, i) => (i === key.i ? { ...k, ...change } : k)).sort((a, b) => a.t - b.t);
  const ops = [{ op: 'set', id: key.id, props: { keys: { ...f.clip.keys, [key.name]: list } } }];
  live ? live.update(ops) : edit(ops, 'Change keyframe');
}
export function removeKey(key) {
  const f = find(S.project, key.id);
  S.key = null;
  if (!f?.clip.keys?.[key.name]) return;
  const keys = { ...f.clip.keys };
  keys[key.name] = keys[key.name].filter((_, i) => i !== key.i);
  if (!keys[key.name].length) delete keys[key.name];
  edit([{ op: 'set', id: key.id, props: { keys: Object.keys(keys).length ? keys : null } }], 'Remove keyframe');
}

/** What the engine uses when a property is left out. */
export const DEFAULTS = {
  x: '50%', y: '50%', scale: 1, rotation: 0, opacity: 1, blur: 0, anchor: 'center', blend: 'normal', size: 72, weight: 600, align: 'center', lineHeight: 1.15, tracking: 0,
  strokeWidth: 0, padding: 0, radius: 0, points: 5, draw: 1, fit: 'cover', focusX: 0.5, focusY: 0.5, trim: 0, speed: 1, brightness: 0, contrast: 0, saturation: 0, temperature: 0, vignette: 0,
  volume: 1, fadeIn: 0, fadeOut: 0, from: 0, decimals: 0, fill: '#FFFFFF', shape: 'rect', chart: 'bar', style: 'clean', tiltX: 0, tiltY: 0, z: 0, extrude: 0, mix: 1, feather: 0, keyRange: 0.35, exposure: 0, highlights: 0, shadows: 0, tint: 0, hue: 0,
};
export const defaultOf = (name) => field(name)?.default ?? DEFAULTS[name];

/** Longest a clip can be on each side, given its source file. */
export function limits(clip) {
  const m = mediaOf(clip);
  if (!hasSound(clip) || clip.loop || !m?.duration) return { min: 0, max: Infinity };
  const speed = clip.speed || 1, trim = clip.trim || 0;
  return { min: clip.start - trim / speed, max: clip.start + (m.duration - trim) / speed };
}
