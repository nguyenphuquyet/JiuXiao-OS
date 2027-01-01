//! Keyed tweens driven by the shared motion tokens.

use std::{collections::HashMap, time::Instant};

use crate::tokens::{MotionToken, MotionTokens};

#[derive(Debug, Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    start: Instant,
    token: MotionToken,
}

impl Tween {
    fn progress(&self, now: Instant) -> f32 {
        let total = self.token.duration().as_secs_f32();
        if total <= 0.0 {
            return 1.0;
        }
        (now.saturating_duration_since(self.start).as_secs_f32() / total).min(1.0)
    }

    fn at(&self, now: Instant) -> f32 {
        self.from + (self.to - self.from) * self.token.sample(self.progress(now))
    }
}

/// One animated number per `(widget id, channel)`.
#[derive(Debug, Default)]
pub struct Animator {
    pub motion: MotionTokens,
    tweens: HashMap<(u32, u8), Tween>,
}

impl Animator {
    /// Current value on the way to `target`. A value seen for the first time is
    /// already there, so nothing animates just because a window opened.
    pub fn to(&mut self, key: (u32, u8), target: f32, token: MotionToken, now: Instant) -> f32 {
        let tween = self.tweens.entry(key).or_insert(Tween { from: target, to: target, start: now, token });
        if tween.to != target {
            *tween = Tween { from: tween.at(now), to: target, start: now, token };
        }
        tween.at(now)
    }

    /// 0 to 1 from the first time `key` is seen, for entering surfaces.
    pub fn enter(&mut self, key: (u32, u8), now: Instant) -> f32 {
        let token = self.motion.normal;
        self.tweens.entry(key).or_insert(Tween { from: 0.0, to: 1.0, start: now, token }).at(now)
    }

    /// Forget a widget so that it enters again next time.
    pub fn forget(&mut self, id: u32) {
        self.tweens.retain(|key, _| key.0 != id);
    }

    /// True while another frame is needed.
    pub fn running(&self, now: Instant) -> bool {
        self.tweens.values().any(|t| t.from != t.to && t.progress(now) < 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn retargets_from_the_current_value() {
        let mut a = Animator::default();
        let token = a.motion.normal;
        let start = Instant::now();
        assert_eq!(a.to((1, 0), 0.0, token, start), 0.0);
        a.to((1, 0), 1.0, token, start);
        let mid = start + Duration::from_millis(60);
        let value = a.to((1, 0), 1.0, token, mid);
        assert!(value > 0.0 && value < 1.0 && a.running(mid));
        assert!((a.to((1, 0), 0.0, token, mid) - value).abs() < 1e-5);
        assert_eq!(a.to((1, 0), 0.0, token, mid + token.duration()), 0.0);
        assert!(!a.running(mid + token.duration()));
    }

    #[test]
    fn reduced_motion_jumps() {
        let mut a = Animator { motion: MotionTokens::reduced(), ..Animator::default() };
        assert_eq!(a.enter((1, 0), Instant::now()), 1.0);
    }
}
