//! Shared motion tokens.
//!
//! Components consume these tokens instead of embedding unrelated durations
//! and curves. Curves are deliberately restrained: no overshoot or bounce.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Easing {
    Linear,
    /// Fast start, long soft landing. Default for entering surfaces.
    Standard,
    /// Quick response with a gentle settle. Used for press and hover feedback.
    Decelerate,
    /// Leaves quickly. Used for closing surfaces.
    Accelerate,
    /// Slightly slower, more deliberate standard curve for large surfaces.
    Emphasized,
}

impl Easing {
    /// Cubic-bezier control points `(x1, y1, x2, y2)`.
    pub const fn control_points(self) -> (f32, f32, f32, f32) {
        match self {
            Self::Linear => (0.0, 0.0, 1.0, 1.0),
            Self::Standard => (0.2, 0.0, 0.0, 1.0),
            Self::Decelerate => (0.05, 0.7, 0.1, 1.0),
            Self::Accelerate => (0.3, 0.0, 0.8, 0.15),
            Self::Emphasized => (0.2, 0.0, 0.0, 1.0),
        }
    }

    /// Evaluate the curve at time `x` in `0.0..=1.0`.
    pub fn sample(self, x: f32) -> f32 {
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let (x1, y1, x2, y2) = self.control_points();
        if self == Self::Linear {
            return x;
        }
        let t = solve_curve_parameter(x, x1, x2);
        cubic(t, y1, y2)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionToken {
    pub duration_ms: u16,
    pub easing: Easing,
}

impl MotionToken {
    pub const fn new(duration_ms: u16, easing: Easing) -> Self {
        Self {
            duration_ms,
            easing,
        }
    }

    pub const fn duration(self) -> Duration {
        Duration::from_millis(self.duration_ms as u64)
    }

    /// Map linear animation progress to eased progress.
    pub fn sample(self, progress: f32) -> f32 {
        self.easing.sample(progress.clamp(0.0, 1.0))
    }
}

/// Motion tokens used by shell components. Values are intentionally short and
/// never overshoot; the longest transition is below half a second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionTokens {
    pub instant: MotionToken,
    pub fast: MotionToken,
    pub normal: MotionToken,
    pub slow: MotionToken,
    pub emphasized: MotionToken,
    pub reduced: bool,
}

impl Default for MotionTokens {
    fn default() -> Self {
        Self {
            instant: MotionToken::new(90, Easing::Decelerate),
            fast: MotionToken::new(140, Easing::Decelerate),
            normal: MotionToken::new(220, Easing::Standard),
            slow: MotionToken::new(360, Easing::Emphasized),
            emphasized: MotionToken::new(420, Easing::Emphasized),
            reduced: false,
        }
    }
}

impl MotionTokens {
    /// Tokens for a user who requested reduced motion: state changes remain
    /// immediate and no spatial easing is applied.
    pub fn reduced() -> Self {
        let instant = MotionToken::new(0, Easing::Linear);
        Self {
            instant,
            fast: instant,
            normal: instant,
            slow: instant,
            emphasized: instant,
            reduced: true,
        }
    }

    pub fn from_reduce_motion(reduce_motion: bool) -> Self {
        if reduce_motion {
            Self::reduced()
        } else {
            Self::default()
        }
    }
}

fn cubic(t: f32, p1: f32, p2: f32) -> f32 {
    let one_minus = 1.0 - t;
    3.0 * one_minus * one_minus * t * p1 + 3.0 * one_minus * t * t * p2 + t * t * t
}

fn cubic_derivative(t: f32, p1: f32, p2: f32) -> f32 {
    let one_minus = 1.0 - t;
    3.0 * one_minus * one_minus * p1
        + 6.0 * one_minus * t * (p2 - p1)
        + 3.0 * t * t * (1.0 - p2)
}

fn solve_curve_parameter(x: f32, x1: f32, x2: f32) -> f32 {
    let mut t = x;
    for _ in 0..8 {
        let error = cubic(t, x1, x2) - x;
        if error.abs() < 1.0e-5 {
            return t;
        }
        let derivative = cubic_derivative(t, x1, x2);
        if derivative.abs() < 1.0e-5 {
            break;
        }
        t = (t - error / derivative).clamp(0.0, 1.0);
    }

    // Newton's method can fail on nearly flat regions. Bisection is slower
    // but guaranteed to converge for the monotonic curves used here.
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..24 {
        t = (low + high) * 0.5;
        if cubic(t, x1, x2) < x {
            low = t;
        } else {
            high = t;
        }
    }
    (low + high) * 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_curves_start_and_end_at_endpoints() {
        for easing in [
            Easing::Linear,
            Easing::Standard,
            Easing::Decelerate,
            Easing::Accelerate,
            Easing::Emphasized,
        ] {
            assert_eq!(easing.sample(0.0), 0.0);
            assert_eq!(easing.sample(1.0), 1.0);
            assert_eq!(easing.sample(-1.0), 0.0);
            assert_eq!(easing.sample(2.0), 1.0);
        }
    }

    #[test]
    fn curves_are_monotonic_and_bounded() {
        for easing in [
            Easing::Linear,
            Easing::Standard,
            Easing::Decelerate,
            Easing::Accelerate,
            Easing::Emphasized,
        ] {
            let mut previous = 0.0;
            for step in 0..=100 {
                let value = easing.sample(step as f32 / 100.0);
                assert!(value >= previous - 1.0e-4, "{easing:?} decreased at {step}");
                assert!((0.0..=1.0).contains(&value));
                previous = value;
            }
        }
    }

    #[test]
    fn standard_curve_is_fast_in_the_middle() {
        // Standard ease has reached most of its distance by the midpoint.
        assert!(Easing::Standard.sample(0.5) > 0.7);
        assert!(Easing::Accelerate.sample(0.5) < 0.3);
    }

    #[test]
    fn tokens_use_expected_durations() {
        let tokens = MotionTokens::default();
        assert_eq!(tokens.fast.duration(), Duration::from_millis(140));
        assert_eq!(tokens.normal.duration(), Duration::from_millis(220));
        assert_eq!(tokens.emphasized.duration(), Duration::from_millis(420));
        assert!(!tokens.reduced);
    }

    #[test]
    fn reduced_motion_removes_delay() {
        let tokens = MotionTokens::from_reduce_motion(true);
        assert!(tokens.reduced);
        assert_eq!(tokens.slow.duration(), Duration::ZERO);
        assert_eq!(tokens.slow.sample(0.3), 0.3);
    }
}

