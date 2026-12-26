//! Easing curves and keyframe sampling. Everything here is a pure function of
//! time, so any frame can be rendered on its own, in any order, on any thread.

/// Names accepted wherever an `ease` is expected, besides `bezier(x1,y1,x2,y2)`.
pub const EASES: &[&str] = &[
    "linear", "hold", "in", "out", "inOut", "inQuart", "outQuart", "inOutQuart", "inExpo",
    "outExpo", "inOutExpo", "inBack", "outBack", "spring", "bounce",
];

/// Maps linear progress `t` (0..=1) through a named curve. Unknown names fall
/// back to `out`; validation reports them before a render gets this far.
pub fn ease(name: &str, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match name {
        "linear" => t,
        "hold" => if t >= 1.0 { 1.0 } else { 0.0 },
        "in" => t.powi(3),
        "inOut" => in_out(t, 3),
        "inQuart" => t.powi(4),
        "outQuart" => 1.0 - (1.0 - t).powi(4),
        "inOutQuart" => in_out(t, 4),
        "inExpo" => if t <= 0.0 { 0.0 } else { 2f32.powf(10.0 * t - 10.0) },
        "outExpo" => if t >= 1.0 { 1.0 } else { 1.0 - 2f32.powf(-10.0 * t) },
        "inOutExpo" => {
            if t <= 0.0 || t >= 1.0 { t }
            else if t < 0.5 { 2f32.powf(20.0 * t - 10.0) / 2.0 }
            else { (2.0 - 2f32.powf(-20.0 * t + 10.0)) / 2.0 }
        }
        "inBack" => 2.70158 * t.powi(3) - 1.70158 * t.powi(2),
        "outBack" => 1.0 + 2.70158 * (t - 1.0).powi(3) + 1.70158 * (t - 1.0).powi(2),
        "spring" => spring(t),
        "bounce" => bounce(t),
        _ => match parse_bezier(name) {
            Some([x1, y1, x2, y2]) => bezier(x1, y1, x2, y2, t),
            None => 1.0 - (1.0 - t).powi(3),
        },
    }
}

pub fn is_ease(name: &str) -> bool {
    EASES.contains(&name) || parse_bezier(name).is_some()
}

fn in_out(t: f32, p: i32) -> f32 {
    if t < 0.5 { 2f32.powi(p - 1) * t.powi(p) } else { 1.0 - (-2.0 * t + 2.0).powi(p) / 2.0 }
}

/// Under-damped spring with about 5% overshoot that is at rest by `t == 1`.
fn spring(t: f32) -> f32 {
    if t >= 1.0 { return 1.0; }
    let (zeta, omega) = (0.69f32, 9.0f32);
    let wd = omega * (1.0 - zeta * zeta).sqrt();
    let decay = (-zeta * omega * t).exp();
    let raw = 1.0 - decay * ((wd * t).cos() + zeta * omega / wd * (wd * t).sin());
    // Blend out the last fraction of a percent so the final frame lands exactly.
    raw + (1.0 - raw) * t.powi(12)
}

fn bounce(t: f32) -> f32 {
    let (n, d) = (7.5625, 2.75);
    if t < 1.0 / d { n * t * t }
    else if t < 2.0 / d { let t = t - 1.5 / d; n * t * t + 0.75 }
    else if t < 2.5 / d { let t = t - 2.25 / d; n * t * t + 0.9375 }
    else { let t = t - 2.625 / d; n * t * t + 0.984375 }
}

fn parse_bezier(s: &str) -> Option<[f32; 4]> {
    let inner = s.strip_prefix("bezier(")?.strip_suffix(')')?;
    let mut out = [0.0; 4];
    let mut parts = inner.split(',');
    for slot in &mut out {
        *slot = parts.next()?.trim().parse().ok().filter(|v: &f32| v.is_finite())?;
    }
    (parts.next().is_none() && (0.0..=1.0).contains(&out[0]) && (0.0..=1.0).contains(&out[2]))
        .then_some(out)
}

fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let at = |a: f32, b: f32, s: f32| {
        let i = 1.0 - s;
        3.0 * i * i * s * a + 3.0 * i * s * s * b + s * s * s
    };
    // x(s) is monotonic for x1, x2 in 0..=1, so bisection always converges.
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..22 {
        let mid = (lo + hi) / 2.0;
        if at(x1, x2, mid) < x { lo = mid } else { hi = mid }
    }
    at(y1, y2, (lo + hi) / 2.0)
}

/// Finds the pair of keyframes around `t`: `(from, to, eased progress)`.
/// `keys` must be sorted by time; the ease belongs to the key being arrived at.
pub fn segment<'a, K>(keys: &'a [K], t: f64, time: impl Fn(&K) -> f64, curve: impl Fn(&K) -> &str)
    -> Option<(&'a K, &'a K, f32)>
{
    let (first, last) = (keys.first()?, keys.last()?);
    if t <= time(first) { return Some((first, first, 0.0)); }
    if t >= time(last) { return Some((last, last, 1.0)); }
    let i = keys.partition_point(|k| time(k) <= t);
    let (a, b) = (&keys[i - 1], &keys[i]);
    let span = (time(b) - time(a)).max(1e-9);
    Some((a, b, ease(curve(b), ((t - time(a)) / span) as f32)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_curve_starts_at_zero_and_lands_on_one() {
        for name in EASES.iter().copied().chain(["bezier(0.2,0,0,1)"]) {
            assert!(ease(name, 0.0).abs() < 1e-3, "{name} starts at {}", ease(name, 0.0));
            assert!((ease(name, 1.0) - 1.0).abs() < 1e-3, "{name} ends at {}", ease(name, 1.0));
            assert!((0..=100).all(|i| ease(name, i as f32 / 100.0).is_finite()));
        }
    }

    #[test]
    fn spring_overshoots_a_little_but_not_wildly() {
        let peak = (0..=200).map(|i| ease("spring", i as f32 / 200.0)).fold(0.0, f32::max);
        assert!(peak > 1.01 && peak < 1.10, "peak {peak}");
    }

    #[test]
    fn bezier_rejects_nonsense() {
        assert!(is_ease("bezier(0.4, 0, 0.2, 1)"));
        for bad in ["bezier(1,2)", "bezier(2,0,0,1)", "bezier(a,b,c,d)", "bezier(0,0,1,1,1)", "wobble"] {
            assert!(!is_ease(bad), "{bad}");
        }
    }

    #[test]
    fn segment_clamps_and_interpolates() {
        let keys = [(1.0, "linear"), (3.0, "linear")];
        let at = |t| segment(&keys, t, |k| k.0, |k| k.1).map(|s| s.2).unwrap();
        assert_eq!(at(0.0), 0.0);
        assert!((at(2.0) - 0.5).abs() < 1e-6);
        assert_eq!(at(9.0), 1.0);
    }
}
