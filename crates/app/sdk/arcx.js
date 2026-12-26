// Write an ArcX film as code. Nothing to install: `arcx run film.js` turns this
// into film.json, and `arcx run film.js --watch` does so each time you save.
// Everything a clip can do is in arcx.d.ts, which your editor reads by itself.

const clip = (type, props) => {
  const { at = 0, for: duration, track, animate, ...rest } = props;
  return { type, start: at, duration, ...rest, ...(track && { track }), ...(animate && { animate }) };
};

export const text = (words, props = {}) => clip('text', { text: words, ...props });
export const image = (src, props = {}) => clip('image', { src, ...props });
export const video = (src, props = {}) => clip('video', { src, ...props });
export const audio = (src, props = {}) => clip('audio', { src, ...props });
export const inner = (src, props = {}) => clip('project', { src, ...props });
/** A 3D body such as 'cube', or a model file such as 'robot.obj'. */
export const model = (what, props = {}) => clip('model', { [/\.(obj|stl)$/i.test(what) ? 'src' : 'body']: what, ...props });
export const shape = (shape, props = {}) => clip('shape', { shape, ...props });
export const number = (to, props = {}) => clip('number', { to, ...props });
export const captions = (words, props = {}) => clip('captions', { words, ...props });
export const chart = (chart, data, props = {}) => clip('chart', { chart, data, ...props });
export const camera = (props = {}) => clip('camera', props);
export const adjust = (props = {}) => clip('adjust', props);

/** An entrance, exit or transition: `enter: move('rise', 0.5)`. */
export const move = (type, duration, ease) => ({ type, ...(duration && { duration }), ...(ease && { ease }) });
/** An effect for `effects: [fx('grain', 0.3)]`. */
export const fx = (type, amount = 0.5, color) => ({ type, amount, ...(color && { color }) });
/** Keyframes from pairs: `keys: { x: keys([0, 100], [2, 900, 'outQuart']) }`. */
export const keys = (...pairs) => pairs.map(([t, v, ease]) => ({ t, v, ...(ease && { ease }) }));

/** Plays clips one after another. `overlap` seconds are shared for a transition. */
export const sequence = (clips, { at = 0, gap = 0, transition } = {}) => {
  let t = at;
  return clips.map((c, n) => {
    const placed = { ...c, start: t, ...(n && transition && !c.transition && { transition }) };
    t += c.duration + gap;
    return placed;
  });
};
/** Moves clips later by `seconds`, each one a little more than the last. */
export const stagger = (clips, each, from = 0) => clips.map((c, n) => ({ ...c, start: c.start + from + n * each }));

const round = (v) => typeof v === 'number' ? Math.round(v * 1e4) / 1e4 : v;

// `animate: { x: (t) => ... }` is played once here and kept as keyframes, with
// the ones a straight line already passes through left out.
const sampled = (f, seconds, fps) => {
  const all = Array.from({ length: Math.round(seconds * fps) + 1 }, (_, n) => ({ t: round(n / fps), v: round(f(n / fps, n)) }));
  const kept = [all[0]];
  for (let from = 0, n = 1; n < all.length; n++) {
    const a = all[from], b = all[n + 1];
    const straight = b && all.slice(from + 1, n + 1).every((k) => Math.abs(a.v + (b.v - a.v) * (k.t - a.t) / (b.t - a.t) - k.v) < Math.max(0.02, Math.abs(k.v) * 2e-4));
    if (!straight) { kept.push({ ...all[n], ease: 'linear' }); from = n; }
  }
  return kept;
};

/** Gathers tracks into a film. A track is a list of clips; later ones are on top. */
export const film = ({ width = 1920, height = 1080, fps = 30, background = '#000000', ...rest } = {}, ...tracks) => ({
  arcx: 1, width, height, fps, background, ...rest,
  tracks: tracks.map((track, n) => {
    const { clips, ...about } = Array.isArray(track) ? { clips: track } : track;
    return {
      id: `track${n + 1}`, ...about,
      clips: clips.flat(Infinity).filter(Boolean).map(({ animate, ...c }) => {
        if (!(c.duration > 0)) throw new Error(`a ${c.type} clip needs \`for\`, its length in seconds`);
        const made = Object.fromEntries(Object.entries(animate || {}).map(([name, f]) => [name, sampled(f, c.duration, fps)]));
        return { ...c, start: round(c.start), duration: round(c.duration), ...((animate || c.keys) && { keys: { ...c.keys, ...made } }) };
      }),
    };
  }),
});
