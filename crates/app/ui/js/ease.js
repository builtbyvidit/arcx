// The same curves as the engine (crates/core/src/anim.rs), used to draw ease
// pictures and to show an animated property's value at the playhead.
const inOut = (t, p) => (t < 0.5 ? 2 ** (p - 1) * t ** p : 1 - (-2 * t + 2) ** p / 2);

export function ease(name, t) {
  t = Math.min(1, Math.max(0, t));
  switch (name) {
    case 'linear': return t;
    case 'hold': return t >= 1 ? 1 : 0;
    case 'in': return t ** 3;
    case 'inOut': return inOut(t, 3);
    case 'inQuart': return t ** 4;
    case 'outQuart': return 1 - (1 - t) ** 4;
    case 'inOutQuart': return inOut(t, 4);
    case 'inExpo': return t <= 0 ? 0 : 2 ** (10 * t - 10);
    case 'outExpo': return t >= 1 ? 1 : 1 - 2 ** (-10 * t);
    case 'inOutExpo': return t <= 0 || t >= 1 ? t : t < 0.5 ? 2 ** (20 * t - 10) / 2 : (2 - 2 ** (-20 * t + 10)) / 2;
    case 'inBack': return 2.70158 * t ** 3 - 1.70158 * t ** 2;
    case 'outBack': return 1 + 2.70158 * (t - 1) ** 3 + 1.70158 * (t - 1) ** 2;
    case 'spring': {
      if (t >= 1) return 1;
      const z = 0.69, w = 9, wd = w * Math.sqrt(1 - z * z);
      const raw = 1 - Math.exp(-z * w * t) * (Math.cos(wd * t) + (z * w / wd) * Math.sin(wd * t));
      return raw + (1 - raw) * t ** 12;
    }
    case 'bounce': {
      const n = 7.5625, d = 2.75;
      if (t < 1 / d) return n * t * t;
      if (t < 2 / d) return n * (t -= 1.5 / d) * t + 0.75;
      if (t < 2.5 / d) return n * (t -= 2.25 / d) * t + 0.9375;
      return n * (t -= 2.625 / d) * t + 0.984375;
    }
  }
  const b = /^bezier\(([^)]*)\)$/.exec(name || '');
  if (!b) return 1 - (1 - t) ** 3;
  const [x1, y1, x2, y2] = b[1].split(',').map(Number);
  const at = (a, c, s) => 3 * (1 - s) ** 2 * s * a + 3 * (1 - s) * s * s * c + s ** 3;
  let lo = 0, hi = 1;
  for (let i = 0; i < 20; i++) { const m = (lo + hi) / 2; at(x1, x2, m) < t ? (lo = m) : (hi = m); }
  return at(y1, y2, (lo + hi) / 2);
}

/** A length in px; percentages are of `whole`. */
export const px = (v, whole) => (typeof v === 'number' ? v : /%\s*$/.test(v) ? (parseFloat(v) / 100) * whole : parseFloat(v) || 0);

/** A clip property `t` seconds into the clip, or undefined when it is not set. */
export function sample(clip, name, t, whole) {
  const keys = clip.keys?.[name];
  if (!keys?.length) return clip[name];
  if (t <= keys[0].t) return keys[0].v;
  const last = keys[keys.length - 1];
  if (t >= last.t) return last.v;
  const i = keys.findIndex((k) => k.t > t);
  const a = keys[i - 1], b = keys[i];
  const p = ease(b.ease || 'inOut', (t - a.t) / (b.t - a.t || 1));
  const unit = [a.v, b.v].every((v) => typeof v === 'string' && v.trim().endsWith('%'));
  if (unit) return Math.round((parseFloat(a.v) + (parseFloat(b.v) - parseFloat(a.v)) * p) * 100) / 100 + '%';
  return px(a.v, whole) + (px(b.v, whole) - px(a.v, whole)) * p;
}
