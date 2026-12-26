// Edit operations applied to a plain project object. The editor uses this to
// show a change at once; the server's answer then replaces the guess.
// Everything here is pure: a changed track or clip is a new object.

export const MIN = 1e-3;
const r6 = (n) => Math.round(n * 1e6) / 1e6;
export const end = (c) => c.start + c.duration;
export const isMedia = (c) => c.type === 'video' || c.type === 'audio' || c.type === 'image';
export const hasSound = (c) => c.type === 'video' || c.type === 'audio';

export function length(p) {
  if (p.duration != null) return p.duration;
  let n = 0;
  for (const t of p.tracks) for (const c of t.clips) n = Math.max(n, end(c));
  return n;
}

export function find(p, id) {
  for (let ti = 0; ti < p.tracks.length; ti++) {
    const ci = p.tracks[ti].clips.findIndex((c) => c.id === id);
    if (ci >= 0) return { ti, ci, track: p.tracks[ti], clip: p.tracks[ti].clips[ci] };
  }
  return null;
}

export function freshId(p, stem, taken = new Set()) {
  const used = new Set(taken);
  for (const t of p.tracks) { used.add(t.id); for (const c of t.clips) used.add(c.id); }
  let n = 1;
  while (used.has(stem + n)) n++;
  return stem + n;
}

/** Moves everything timed inside a clip when its start moves by `by` seconds. */
function shiftInside(clip, by, duration) {
  const out = { ...clip };
  if (clip.words) out.words = clip.words
    .map((w) => ({ ...w, t: r6(w.t - by) }))
    .filter((w) => w.t > -0.05 && w.t < duration);
  if (clip.keys) {
    out.keys = {};
    for (const k in clip.keys) out.keys[k] = clip.keys[k].map((x) => ({ ...x, t: r6(x.t - by) }));
  }
  if (hasSound(clip) && by) out.trim = Math.max(0, r6((clip.trim || 0) + by * (clip.speed || 1)));
  return out;
}

function setProps(target, props) {
  const out = { ...target };
  for (const k in props) props[k] == null ? delete out[k] : (out[k] = props[k]);
  return out;
}

export function apply(project, ops) {
  const p = { ...project, tracks: project.tracks.map((t) => ({ ...t, clips: t.clips.slice() })) };
  const put = (f, clip) => { p.tracks[f.ti].clips[f.ci] = clip; };
  const sort = (t) => t.clips.sort((a, b) => a.start - b.start);

  for (const op of ops) {
    switch (op.op) {
      case 'add': {
        const t = p.tracks.find((x) => x.id === op.track);
        if (!t) break;
        t.clips.push({ ...op.clip, id: op.clip.id || freshId(p, op.clip.type) });
        sort(t);
        break;
      }
      case 'set': {
        const f = find(p, op.id);
        if (f) put(f, setProps(f.clip, op.props));
        break;
      }
      case 'remove': {
        const ids = new Set(op.ids);
        for (const t of p.tracks) {
          const gone = t.clips.filter((c) => ids.has(c.id));
          if (!gone.length) continue;
          t.clips = t.clips.filter((c) => !ids.has(c.id)).map((c) => {
            const by = op.ripple ? gone.reduce((n, g) => n + (g.start < c.start ? g.duration : 0), 0) : 0;
            return by ? { ...c, start: Math.max(0, r6(c.start - by)) } : c;
          });
        }
        break;
      }
      case 'move': {
        const f = find(p, op.id);
        if (!f) break;
        const clip = { ...f.clip, start: Math.max(0, r6(op.start ?? f.clip.start)) };
        const to = p.tracks.find((x) => x.id === op.track) || f.track;
        f.track.clips.splice(f.ci, 1);
        to.clips.push(clip);
        sort(to);
        break;
      }
      case 'trim': {
        const f = find(p, op.id);
        if (!f) break;
        const start = Math.max(0, op.start ?? f.clip.start), stop = op.end ?? end(f.clip);
        const duration = Math.max(MIN, r6(stop - start));
        const by = r6(start - f.clip.start);
        put(f, { ...(by ? shiftInside(f.clip, by, duration) : f.clip), start: r6(start), duration });
        sort(f.track);
        break;
      }
      case 'split': {
        const f = find(p, op.id);
        if (!f || op.t <= f.clip.start + MIN || op.t >= end(f.clip) - MIN) break;
        const at = r6(op.t - f.clip.start);
        const left = { ...f.clip, duration: at };
        const right = { ...shiftInside(f.clip, at, f.clip.duration - at), id: freshId(p, f.clip.id.replace(/\d+$/, '')), start: r6(op.t), duration: r6(f.clip.duration - at) };
        if (left.words) left.words = left.words.filter((w) => w.t < at);
        delete left.exit; delete left.fadeOut;
        delete right.enter; delete right.transition; delete right.fadeIn;
        f.track.clips.splice(f.ci, 1, left, right);
        break;
      }
      case 'addTrack': {
        const t = { id: op.id || freshId(p, 'track'), clips: [] };
        if (op.name) t.name = op.name;
        p.tracks.splice(op.index ?? p.tracks.length, 0, t);
        break;
      }
      case 'setTrack': {
        const i = p.tracks.findIndex((t) => t.id === op.id);
        if (i >= 0) p.tracks[i] = setProps(p.tracks[i], op.props);
        break;
      }
      case 'moveTrack': {
        const i = p.tracks.findIndex((t) => t.id === op.id);
        if (i >= 0) p.tracks.splice(op.index, 0, p.tracks.splice(i, 1)[0]);
        break;
      }
      case 'removeTrack': p.tracks = p.tracks.filter((t) => t.id !== op.id); break;
      case 'setProject': Object.assign(p, setProps(p, op.props)); for (const k in op.props) if (op.props[k] == null) delete p[k]; break;
    }
  }
  return p;
}
