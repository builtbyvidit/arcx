//! RGBA to the YUV 4:2:0 that video encoders take.
//!
//! BT.709, limited range. Everything is 16-bit integer maths in plain loops
//! over rows, which the compiler turns into SIMD. On x86 the same code is
//! also compiled for AVX2 and chosen when the processor has it.

/// Converts one frame. `out` becomes Y, then U, then V; each chroma sample is
/// the average of a 2x2 block. Alpha is ignored. Odd sizes repeat the last
/// row or column, and the chroma planes round up.
pub fn rgba_to_yuv420(rgba: &[u8], width: usize, height: usize, out: &mut Vec<u8>) {
    assert_eq!(rgba.len(), width * height * 4, "frame size does not match {width}x{height}");
    let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
    // The old contents are overwritten in full, so there is no need to clear them.
    out.resize(width * height + 2 * cw * ch, 0);
    if width == 0 || height == 0 { return; }
    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: the processor was just checked for AVX2.
        unsafe { convert_avx2(rgba, width, height, out) };
        return;
    }
    convert(rgba, width, height, out);
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn convert_avx2(rgba: &[u8], width: usize, height: usize, out: &mut [u8]) { convert(rgba, width, height, out) }

#[inline(always)]
fn convert(rgba: &[u8], width: usize, height: usize, out: &mut [u8]) {
    let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
    let (y, chroma) = out.split_at_mut(width * height);
    let (u, v) = chroma.split_at_mut(cw * ch);
    let row = width * 4;
    for cy in 0..ch {
        let top = &rgba[cy * 2 * row..][..row];
        let last = cy * 2 + 1 >= height;
        let low = if last { top } else { &rgba[(cy * 2 + 1) * row..][..row] };
        let ys = &mut y[cy * 2 * width..];
        luma(top, &mut ys[..width]);
        if !last { luma(low, &mut ys[width..2 * width]); }
        chroma_row(top, low, &mut u[cy * cw..][..cw], &mut v[cy * cw..][..cw]);
    }
}

/// 219/255 * (0.2126, 0.7152, 0.0722) in 1/256ths, nudged to sum to 220 so
/// that white lands on 235. The largest sum, 60324, fits in 16 bits.
#[inline(always)]
fn luma(rgba: &[u8], y: &mut [u8]) {
    for (p, y) in rgba.chunks_exact(4).zip(y) {
        let sum = p[0] as u16 * 47 + p[1] as u16 * 157 + p[2] as u16 * 16 + (16 << 8) + 128;
        *y = (sum >> 8) as u8;
    }
}

#[inline(always)]
fn chroma_row(top: &[u8], low: &[u8], u: &mut [u8], v: &mut [u8]) {
    for (((a, b), u), v) in top.chunks_exact(8).zip(low.chunks_exact(8)).zip(u.iter_mut()).zip(v.iter_mut()) {
        let mean = |c: usize| (a[c] as u16 + a[c + 4] as u16 + b[c] as u16 + b[c + 4] as u16 + 2) >> 2;
        (*u, *v) = chroma(mean(0), mean(1), mean(2));
    }
    if top.len() % 8 != 0 {
        let (a, b) = (&top[top.len() - 4..], &low[low.len() - 4..]);
        let mean = |c: usize| (a[c] as u16 + b[c] as u16 + 1) >> 1;
        let end = u.len() - 1;
        (u[end], v[end]) = chroma(mean(0), mean(1), mean(2));
    }
}

/// The negative terms wrap around, but the full sum is always within
/// 4336..=61456, so the wrapped result is the true one. Each set of weights
/// adds up to zero, which keeps greys at exactly 128.
#[inline(always)]
fn chroma(r: u16, g: u16, b: u16) -> (u8, u8) {
    let middle = (128 << 8) + 128;
    let u = (b * 112).wrapping_add(middle).wrapping_sub(r * 26).wrapping_sub(g * 86);
    let v = (r * 112).wrapping_add(middle).wrapping_sub(g * 102).wrapping_sub(b * 10);
    ((u >> 8) as u8, (v >> 8) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(rgb: [u8; 3]) -> [u8; 3] {
        let frame: Vec<u8> = [rgb[0], rgb[1], rgb[2], 255].repeat(16 * 4);
        let mut out = Vec::new();
        rgba_to_yuv420(&frame, 16, 4, &mut out);
        assert_eq!(out.len(), 16 * 4 * 3 / 2);
        [out[0], out[64], out[80]]
    }

    #[test]
    fn black_white_and_greys_are_exact() {
        assert_eq!(solid([255; 3]), [235, 128, 128]);
        assert_eq!(solid([0; 3]), [16, 128, 128]);
        for g in 0..=255u8 {
            let [y, u, v] = solid([g; 3]);
            assert_eq!((u, v), (128, 128));
            assert!((y as f64 - (16.0 + g as f64 * 219.0 / 255.0)).abs() <= 1.0, "{g} gives {y}");
        }
    }

    #[test]
    fn colours_are_within_one_step_of_the_standard() {
        let mut worst = 0f64;
        for r in (0..=255).step_by(15) { for g in (0..=255).step_by(15) { for b in (0..=255).step_by(15) {
            let [y, u, v] = solid([r as u8, g as u8, b as u8]).map(f64::from);
            let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
            let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let want = [16.0 + 219.0 * l, 128.0 + 224.0 * (b - l) / 1.8556, 128.0 + 224.0 * (r - l) / 1.5748];
            for (got, want) in [y, u, v].into_iter().zip(want) { worst = worst.max((got - want.round()).abs()); }
        } } }
        assert!(worst <= 1.0, "off by {worst}");
    }

    #[test]
    fn chroma_is_the_mean_of_each_block() {
        // Left block: two red and two blue pixels. Right block: grey.
        let (r, b, g) = ([255, 0, 0, 255], [0, 0, 255, 255], [90, 90, 90, 255]);
        let frame = [r, b, g, g, b, r, g, g].concat();
        let mut out = Vec::new();
        rgba_to_yuv420(&frame, 4, 2, &mut out);
        let [_, u, v] = solid([128, 0, 128]);
        assert_eq!(&out[8..], &[u, 128, v, 128]);
    }

    #[test]
    fn both_code_paths_and_odd_sizes_agree() {
        for (w, h) in [(1, 1), (5, 3), (64, 7), (131, 66)] {
            let frame: Vec<u8> = (0..w * h * 4).map(|i| (i * 7919 % 251) as u8).collect();
            let mut fast = Vec::new();
            rgba_to_yuv420(&frame, w, h, &mut fast);
            let mut plain = vec![0; fast.len()];
            convert(&frame, w, h, &mut plain);
            assert_eq!(fast, plain, "{w}x{h}");
        }
    }

    /// `cargo test -p arcx-av --release -- --ignored --nocapture speed`
    #[test]
    #[ignore = "a measurement, not a check"]
    fn speed_at_1080p() {
        let frame: Vec<u8> = (0..1920 * 1080 * 4).map(|i| (i * 31 % 253) as u8).collect();
        let mut out = Vec::new();
        rgba_to_yuv420(&frame, 1920, 1080, &mut out);
        let time = |f: &mut dyn FnMut()| (0..100).map(|_| { let t = std::time::Instant::now(); f(); t.elapsed().as_secs_f64() * 1e3 }).fold(f64::MAX, f64::min);
        println!("best of 100: {:.2} ms", time(&mut || rgba_to_yuv420(&frame, 1920, 1080, &mut out)));
        println!("without AVX2: {:.2} ms", time(&mut || convert(&frame, 1920, 1080, &mut out)));
    }
}
