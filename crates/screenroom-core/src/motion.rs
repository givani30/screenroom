//! Centralized, platform-independent motion primitives for Screenroom.
//!
//! All animations are designed to be continuously interruptible and retargetable
//! during rapid D-pad navigation, sample consistently against a small presentation
//! lead for immediate Frame-1 feedback, and settle cleanly to `is_settled() == true`
//! so the renderer emits zero idle frames.

use std::time::{Duration, Instant};

/// Shared motion tokens across Home, shelves, hero, and overlays.
pub struct MotionTokens;

impl MotionTokens {
    /// Target presentation lead for Frame-1 responsiveness at 60 Hz.
    pub const FRAME_LEAD: Duration = Duration::from_millis(16);

    /// Tactile focus elevation & ring spring (~140 ms settle, near-critically damped).
    pub const FOCUS_STIFFNESS: f32 = 680.0;
    pub const FOCUS_DAMPING: f32 = 48.0;

    /// Horizontal shelf scroll spring (~180 ms settle, critically damped, zero overshoot).
    pub const SCROLL_X_STIFFNESS: f32 = 400.0;
    pub const SCROLL_X_DAMPING: f32 = 40.0;

    /// Vertical shelf scroll spring (~220 ms settle, critically damped, zero overshoot).
    pub const SCROLL_Y_STIFFNESS: f32 = 300.0;
    pub const SCROLL_Y_DAMPING: f32 = 34.64;

    /// Subtle backdrop parallax spring (smooth cinema drift behind foreground).
    pub const PARALLAX_STIFFNESS: f32 = 220.0;
    pub const PARALLAX_DAMPING: f32 = 29.7;

    /// Hero artwork crossfade duration.
    pub const HERO_FADE: Duration = Duration::from_millis(260);

    /// Hero copy entrance/retarget transition duration.
    pub const HERO_COPY: Duration = Duration::from_millis(180);

    /// Artwork-adaptive ambient color interpolation duration.
    pub const AMBIENT_COLOR: Duration = Duration::from_millis(400);

    /// Modal/overlay entrance duration.
    pub const MODAL: Duration = Duration::from_millis(160);
}

/// Standard Material/Compose fast-out slow-in easing: cubic Bézier (0.4, 0, 0.2, 1).
pub fn fast_out_slow_in(progress: f32) -> f32 {
    if progress <= 0.0 {
        return 0.0;
    }
    if progress >= 1.0 {
        return 1.0;
    }
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..12 {
        let t = (low + high) * 0.5;
        let inverse = 1.0 - t;
        let x = 1.2 * inverse * inverse * t + 0.6 * inverse * t * t + t * t * t;
        if x < progress {
            low = t;
        } else {
            high = t;
        }
    }
    let t = (low + high) * 0.5;
    t * t * (3.0 - 2.0 * t)
}

/// Smooth cubic ease-out for copy settles and ambient color transitions.
pub fn ease_out_cubic(progress: f32) -> f32 {
    let t = progress.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Continuously retargetable 1D damped spring with zero-idle settle detection.
#[derive(Clone, Debug)]
pub struct Spring1D {
    position: f32,
    velocity: f32,
    target: f32,
    stiffness: f32,
    damping: f32,
    pos_epsilon: f32,
    vel_epsilon: f32,
    last_sample: Option<Instant>,
}

impl Spring1D {
    pub fn new(initial: f32, stiffness: f32, damping: f32, pos_epsilon: f32) -> Self {
        Self {
            position: initial,
            velocity: 0.0,
            target: initial,
            stiffness,
            damping,
            pos_epsilon,
            vel_epsilon: pos_epsilon * 10.0,
            last_sample: None,
        }
    }

    pub fn focus(initial: f32) -> Self {
        Self::new(
            initial,
            MotionTokens::FOCUS_STIFFNESS,
            MotionTokens::FOCUS_DAMPING,
            0.002,
        )
    }

    pub fn scroll_x(initial: f32) -> Self {
        Self::new(
            initial,
            MotionTokens::SCROLL_X_STIFFNESS,
            MotionTokens::SCROLL_X_DAMPING,
            0.35,
        )
    }

    pub fn scroll_y(initial: f32) -> Self {
        Self::new(
            initial,
            MotionTokens::SCROLL_Y_STIFFNESS,
            MotionTokens::SCROLL_Y_DAMPING,
            0.35,
        )
    }

    pub fn parallax(initial: f32) -> Self {
        Self::new(
            initial,
            MotionTokens::PARALLAX_STIFFNESS,
            MotionTokens::PARALLAX_DAMPING,
            0.15,
        )
    }

    pub fn position(&self) -> f32 {
        self.position
    }

    pub fn velocity(&self) -> f32 {
        self.velocity
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn is_settled(&self) -> bool {
        self.last_sample.is_none()
            && (self.position - self.target).abs() <= self.pos_epsilon
            && self.velocity.abs() <= self.vel_epsilon
    }

    /// Immediately snaps position and target with zero velocity.
    pub fn snap(&mut self, value: f32) {
        self.position = value;
        self.target = value;
        self.velocity = 0.0;
        self.last_sample = None;
    }

    /// Sets a new target while preserving live position and velocity.
    pub fn retarget(&mut self, target: f32, now: Instant) {
        if (self.target - target).abs() <= self.pos_epsilon * 0.5
            && (self.position - target).abs() <= self.pos_epsilon
            && self.velocity.abs() <= self.vel_epsilon
        {
            self.snap(target);
            return;
        }
        self.target = target;
        if self.last_sample.is_none() {
            self.last_sample = Some(now);
        }
    }

    /// Advances the spring to `now + lead` and returns the sampled position.
    pub fn sample(&mut self, now: Instant, lead: Duration, reduce_motion: bool) -> f32 {
        if reduce_motion {
            self.snap(self.target);
            return self.position;
        }
        let Some(last) = self.last_sample else {
            return self.position;
        };
        let sample_time = now + lead;
        if sample_time > last {
            let total_dt = sample_time.duration_since(last).as_secs_f32().min(0.1);
            self.integrate(total_dt);
            self.last_sample = Some(sample_time);
        }
        if (self.position - self.target).abs() <= self.pos_epsilon
            && self.velocity.abs() <= self.vel_epsilon
        {
            self.position = self.target;
            self.velocity = 0.0;
            self.last_sample = None;
        }
        self.position
    }

    fn integrate(&mut self, total_dt: f32) {
        const MAX_STEP: f32 = 0.004;
        let mut remaining = total_dt;
        while remaining > 0.0 {
            let dt = remaining.min(MAX_STEP);
            let displacement = self.position - self.target;
            let force = -self.stiffness * displacement - self.damping * self.velocity;
            self.velocity += force * dt;
            self.position += self.velocity * dt;
            remaining -= dt;
        }
    }
}

/// Paired 2D damped spring for smooth scrolling and backdrop parallax.
#[derive(Clone, Debug)]
pub struct Spring2D {
    pub x: Spring1D,
    pub y: Spring1D,
}

impl Spring2D {
    pub fn new(x: Spring1D, y: Spring1D) -> Self {
        Self { x, y }
    }

    pub fn parallax() -> Self {
        Self::new(Spring1D::parallax(0.0), Spring1D::parallax(0.0))
    }

    pub fn scroll(x: f32, y: f32) -> Self {
        Self::new(Spring1D::scroll_x(x), Spring1D::scroll_y(y))
    }

    pub fn position(&self) -> (f32, f32) {
        (self.x.position(), self.y.position())
    }

    pub fn target(&self) -> (f32, f32) {
        (self.x.target(), self.y.target())
    }

    pub fn is_settled(&self) -> bool {
        self.x.is_settled() && self.y.is_settled()
    }

    pub fn snap(&mut self, x: f32, y: f32) {
        self.x.snap(x);
        self.y.snap(y);
    }

    pub fn retarget(&mut self, x: f32, y: f32, now: Instant) {
        self.x.retarget(x, now);
        self.y.retarget(y, now);
    }

    pub fn sample(&mut self, now: Instant, lead: Duration, reduce_motion: bool) -> (f32, f32) {
        (
            self.x.sample(now, lead, reduce_motion),
            self.y.sample(now, lead, reduce_motion),
        )
    }
}

/// Continuously retargetable RGB color interpolation with ease-out cubic motion.
#[derive(Clone, Debug)]
pub struct ColorLerp {
    from: [f32; 3],
    current: [f32; 3],
    target: [f32; 3],
    started: Option<Instant>,
    duration: Duration,
}

impl ColorLerp {
    pub fn new(initial: [f32; 3], duration: Duration) -> Self {
        Self {
            from: initial,
            current: initial,
            target: initial,
            started: None,
            duration,
        }
    }

    pub fn current(&self) -> [f32; 3] {
        self.current
    }

    pub fn is_settled(&self) -> bool {
        self.started.is_none()
    }

    pub fn snap(&mut self, color: [f32; 3]) {
        self.from = color;
        self.current = color;
        self.target = color;
        self.started = None;
    }

    pub fn retarget(
        &mut self,
        target: [f32; 3],
        now: Instant,
        lead: Duration,
        reduce_motion: bool,
    ) {
        if color_close(self.target, target) {
            return;
        }
        if reduce_motion || self.duration.is_zero() {
            self.snap(target);
            return;
        }
        // Snapshot the current interpolated color so rapid navigation never jumps.
        let _ = self.sample(now, lead, false);
        self.from = self.current;
        self.target = target;
        // `sample` applies the frame lead. Start the new segment at the same
        // effective instant so sampling again in this frame does not apply the
        // lead interval twice after a retarget.
        self.started = Some(now + lead);
    }

    pub fn sample(&mut self, now: Instant, lead: Duration, reduce_motion: bool) -> [f32; 3] {
        if reduce_motion {
            self.snap(self.target);
            return self.current;
        }
        let Some(started) = self.started else {
            return self.current;
        };
        let elapsed = (now + lead).saturating_duration_since(started);
        let raw = elapsed.as_secs_f32() / self.duration.as_secs_f32();
        if raw >= 1.0 {
            self.snap(self.target);
            return self.current;
        }
        let t = ease_out_cubic(raw);
        for i in 0..3 {
            self.current[i] = self.from[i] + (self.target[i] - self.from[i]) * t;
        }
        self.current
    }
}

fn color_close(a: [f32; 3], b: [f32; 3]) -> bool {
    const EPS: f32 = 1.0 / 512.0;
    (a[0] - b[0]).abs() <= EPS && (a[1] - b[1]).abs() <= EPS && (a[2] - b[2]).abs() <= EPS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_shows_frame1_progress_and_settles_with_zero_idle() {
        let start = Instant::now();
        let mut spring = Spring1D::focus(0.0);
        assert!(spring.is_settled());

        spring.retarget(1.0, start);
        assert!(!spring.is_settled());

        let frame1 = spring.sample(start, MotionTokens::FRAME_LEAD, false);
        assert!(
            frame1 > 0.05 && frame1 < 0.35,
            "Frame 1 should show immediate motion without jumping: {frame1}"
        );

        // Simulate 60 Hz ticks for 400 ms.
        let mut now = start;
        for _ in 0..24 {
            now += Duration::from_millis(16);
            spring.sample(now, MotionTokens::FRAME_LEAD, false);
        }
        assert!(spring.is_settled(), "Spring must settle cleanly");
        assert_eq!(spring.position(), 1.0);
        assert_eq!(spring.velocity(), 0.0);
    }

    #[test]
    fn spring_retargeting_preserves_continuity_during_rapid_reversals() {
        let start = Instant::now();
        let mut spring = Spring1D::scroll_x(0.0);
        spring.retarget(200.0, start);

        let mid = start + Duration::from_millis(48);
        let before = spring.sample(mid, MotionTokens::FRAME_LEAD, false);
        assert!(before > 0.0 && before < 200.0);

        // Reverse target mid-flight.
        spring.retarget(0.0, mid);
        let immediately_after = spring.sample(mid, MotionTokens::FRAME_LEAD, false);
        assert!(
            (immediately_after - before).abs() < 1e-3,
            "Retargeting mid-flight must not jump: before={before}, after={immediately_after}"
        );

        let mut now = mid;
        for _ in 0..40 {
            now += Duration::from_millis(16);
            spring.sample(now, MotionTokens::FRAME_LEAD, false);
        }
        assert!(spring.is_settled());
        assert_eq!(spring.position(), 0.0);
    }

    #[test]
    fn reduce_motion_snaps_springs_and_colors_immediately() {
        let start = Instant::now();
        let mut spring = Spring1D::focus(0.0);
        spring.retarget(1.0, start);
        assert_eq!(spring.sample(start, MotionTokens::FRAME_LEAD, true), 1.0);
        assert!(spring.is_settled());

        let mut color = ColorLerp::new([0.0, 0.0, 0.0], MotionTokens::AMBIENT_COLOR);
        color.retarget([1.0, 0.5, 0.25], start, MotionTokens::FRAME_LEAD, true);
        assert_eq!(color.current(), [1.0, 0.5, 0.25]);
        assert!(color.is_settled());
    }

    #[test]
    fn color_lerp_retargets_smoothly_without_jumping() {
        let start = Instant::now();
        let mut color = ColorLerp::new([0.0, 0.0, 0.0], MotionTokens::AMBIENT_COLOR);
        color.retarget([1.0, 0.0, 0.0], start, MotionTokens::FRAME_LEAD, false);

        let mid = start + Duration::from_millis(160);
        let at_mid = color.sample(mid, MotionTokens::FRAME_LEAD, false);
        assert!(at_mid[0] > 0.5 && at_mid[0] < 0.99);

        color.retarget([0.0, 0.0, 1.0], mid, MotionTokens::FRAME_LEAD, false);
        let next = color.sample(
            mid + Duration::from_millis(16),
            MotionTokens::FRAME_LEAD,
            false,
        );
        assert!(
            (next[0] - at_mid[0]).abs() < 0.25 && next[2] > 0.0,
            "Retargeted color should transition smoothly from live value: mid={at_mid:?}, next={next:?}"
        );

        let done = color.sample(
            mid + Duration::from_millis(450),
            MotionTokens::FRAME_LEAD,
            false,
        );
        assert_eq!(done, [0.0, 0.0, 1.0]);
        assert!(color.is_settled());
    }

    #[test]
    fn color_lerp_does_not_apply_frame_lead_twice_when_retargeted() {
        let start = Instant::now();
        let lead = MotionTokens::FRAME_LEAD;
        let mut color = ColorLerp::new([0.0, 0.0, 0.0], MotionTokens::AMBIENT_COLOR);
        color.retarget([1.0, 0.0, 0.0], start, lead, false);
        let retarget_at = start + Duration::from_millis(100);
        let before = color.sample(retarget_at, lead, false);
        color.retarget([0.0, 0.0, 1.0], retarget_at, lead, false);
        let same_frame = color.sample(retarget_at, lead, false);
        assert_eq!(same_frame, before);
    }
}
