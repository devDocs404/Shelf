use gpui::{Animation, Rgba, bounce, ease_in_out};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

static REDUCED: AtomicBool = AtomicBool::new(false);

/// Turns movement off everywhere. Returns whether the value changed.
pub fn set_reduced(on: bool) -> bool {
    REDUCED.swap(on, Ordering::Relaxed) != on
}

pub fn is_reduced() -> bool {
    REDUCED.load(Ordering::Relaxed)
}

/// An animation that is already over on its first frame.
fn finished() -> Animation {
    Animation::new(Duration::from_millis(1)).with_easing(|_| 1.0)
}

/// A one-time transition. With reduced motion it goes straight to its end state.
pub fn timed(millis: u64, easing: fn(f32) -> f32) -> Animation {
    if is_reduced() {
        return finished();
    }
    Animation::new(Duration::from_millis(millis)).with_easing(easing)
}

/// Repeats until its element goes away. With reduced motion it holds still at its end state.
pub fn looping(millis: u64) -> Animation {
    if is_reduced() {
        return finished();
    }
    Animation::new(Duration::from_millis(millis)).repeat()
}

/// Swings back and forth until its element goes away.
pub fn pulsing(millis: u64) -> Animation {
    if is_reduced() {
        return finished();
    }
    Animation::new(Duration::from_millis(millis))
        .repeat()
        .with_easing(bounce(ease_in_out))
}

pub fn linear(t: f32) -> f32 {
    t.clamp(0.0, 1.0)
}

/// Evaluates a 1D cubic-bezier curve `(x1, y1, x2, y2)` at normalized time `t`.
/// Output is strictly clamped to `[0.0, 1.0]` to satisfy GPUI's `AnimationElement` invariant.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }

    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;

    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;

    let sample_x = |u: f32| ((ax * u + bx) * u + cx) * u;
    let sample_dx = |u: f32| (3.0 * ax * u + 2.0 * bx) * u + cx;
    let sample_y = |u: f32| ((ay * u + by) * u + cy) * u;

    // Newton-Raphson with safe binary-search fallback.
    let mut u = x;
    let mut solved = false;
    for _ in 0..6 {
        let err = sample_x(u) - x;
        if err.abs() < 1e-5 {
            solved = true;
            break;
        }
        let d = sample_dx(u);
        if d.abs() < 1e-6 {
            break;
        }
        let next = u - err / d;
        if !(0.0..=1.0).contains(&next) {
            break;
        }
        u = next;
    }

    if !solved {
        let mut lo = 0.0f32;
        let mut hi = 1.0f32;
        u = x;
        for _ in 0..12 {
            let sx = sample_x(u);
            if sx < x {
                lo = u;
            } else {
                hi = u;
            }
            u = 0.5 * (lo + hi);
        }
    }

    sample_y(u).clamp(0.0, 1.0)
}

/// Apple fluid deceleration curve — brisk start, silky long settle.
pub fn apple_ease(t: f32) -> f32 {
    cubic_bezier(0.22, 1.0, 0.36, 1.0, t)
}

/// Snappy launch curve — ideal for popovers, morphing pills, and switches.
pub fn snappy_ease(t: f32) -> f32 {
    cubic_bezier(0.16, 1.0, 0.30, 1.0, t)
}

/// Smooth Hermite S-curve for scrim fades and content opacity ramps.
pub fn smooth_step(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Channel-wise linear color interpolation across RGBA.
pub fn lerp_color(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: lerp(a.r, b.r, t),
        g: lerp(a.g, b.g, t),
        b: lerp(a.b, b.b, t),
        a: lerp(a.a, b.a, t),
    }
}

/// Maps a shared `[0.0, 1.0]` timeline to per-row staggered progress eased with `apple_ease`.
pub fn stagger_t(global_t: f32, index: usize, max_index: usize) -> f32 {
    let delay = (index.min(max_index) as f32) * 0.085;
    let span = (1.0 - delay).max(0.35);
    let local = ((global_t - delay) / span).clamp(0.0, 1.0);
    apple_ease(local)
}

#[cfg(test)]
mod tests {
    use super::{apple_ease, cubic_bezier, lerp_color, smooth_step, snappy_ease, stagger_t};
    use gpui::Rgba;

    #[test]
    fn easing_curves_stay_in_unit_interval_and_are_monotonic() {
        for f in [apple_ease, snappy_ease, smooth_step] {
            assert_eq!(f(0.0), 0.0);
            assert_eq!(f(1.0), 1.0);
            let mut prev = 0.0;
            for i in 0..=40 {
                let t = i as f32 / 40.0;
                let y = f(t);
                assert!((0.0..=1.0).contains(&y), "out of bounds at t={t}: {y}");
                assert!(y + 1e-5 >= prev, "non-monotonic at t={t}: {y} < {prev}");
                prev = y;
            }
        }
        assert_eq!(cubic_bezier(0.2, 0.9, 0.3, 1.0, -0.5), 0.0);
        assert_eq!(cubic_bezier(0.2, 0.9, 0.3, 1.0, 1.5), 1.0);
    }

    #[test]
    fn lerp_color_and_stagger_behave_accurately() {
        let a = Rgba {
            r: 0.0,
            g: 0.2,
            b: 0.4,
            a: 0.0,
        };
        let b = Rgba {
            r: 1.0,
            g: 0.8,
            b: 0.6,
            a: 1.0,
        };
        assert_eq!(lerp_color(a, b, 0.0), a);
        assert_eq!(lerp_color(a, b, 1.0), b);
        let mid = lerp_color(a, b, 0.5);
        assert!((mid.r - 0.5).abs() < 1e-5);
        assert!((mid.a - 0.5).abs() < 1e-5);

        let r0 = stagger_t(0.3, 0, 5);
        let r1 = stagger_t(0.3, 1, 5);
        let r2 = stagger_t(0.3, 2, 5);
        assert!(r0 >= r1 && r1 >= r2);
        assert_eq!(stagger_t(0.0, 0, 5), 0.0);
        assert_eq!(stagger_t(1.0, 5, 5), 1.0);
    }
}
