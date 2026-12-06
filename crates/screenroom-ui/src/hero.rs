use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    Context, ImageSource, IntoElement, ObjectFit, Pixels, Render, Size, Window, div, img,
    linear_color_stop, linear_gradient, prelude::*, rgb, rgba,
};

const FADE_DURATION: Duration = Duration::from_millis(230);

pub(crate) struct HeroBackdrop {
    fallback: ImageSource,
    target: Option<ImageSource>,
    size: Size<Pixels>,
    fade: HeroFade,
}

impl HeroBackdrop {
    pub fn new(fallback: ImageSource) -> Self {
        Self {
            fallback,
            target: None,
            size: Size::default(),
            fade: HeroFade::default(),
        }
    }

    pub fn set_target(
        &mut self,
        target: Option<ImageSource>,
        size: Size<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.size != size || !same_image(&self.target, &target) {
            self.size = size;
            if target.is_none() {
                self.fade = HeroFade::default();
            }
            self.target = target;
            cx.notify();
        }
    }
}

impl Render for HeroBackdrop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (previous, opacity) =
            self.fade
                .update(self.target.clone(), cx.reduce_motion(), Instant::now());
        if opacity < 1.0 {
            window.request_animation_frame();
        }
        let base = previous
            .or_else(|| (self.target.is_none() || opacity < 1.0).then(|| self.fallback.clone()));
        let layer = |image, opacity| {
            img(image)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
                .opacity(opacity)
        };
        let tint = if self.target.is_some() {
            0x0a0d1333
        } else {
            0x0a0d13a6
        };
        div()
            .absolute()
            .top_0()
            .right_0()
            .w(self.size.width)
            .h(self.size.height)
            .overflow_hidden()
            .when_some(base, |backdrop, image| backdrop.child(layer(image, 1.0)))
            .when_some(self.target.clone(), |backdrop, image| {
                backdrop.child(layer(image, opacity))
            })
            .child(div().absolute().inset_0().bg(linear_gradient(
                180.0,
                linear_color_stop(rgba(tint), 0.0),
                linear_color_stop(rgb(0x0a0d13), 1.0),
            )))
    }
}

#[derive(Default)]
struct HeroFade {
    current: Option<ImageSource>,
    outgoing: Option<ImageSource>,
    started: Option<Instant>,
    initial_opacity: f32,
}

impl HeroFade {
    pub fn update(
        &mut self,
        target: Option<ImageSource>,
        reduce_motion: bool,
        now: Instant,
    ) -> (Option<ImageSource>, f32) {
        if reduce_motion || target.is_none() {
            self.current = target;
            self.outgoing = None;
            self.started = None;
            return (None, 1.0);
        }

        if !same_image(&target, &self.current) {
            let opacity = self.opacity(now);
            if self.started.is_some() && opacity < 1.0 && same_image(&target, &self.outgoing) {
                self.initial_opacity = 1.0 - opacity;
                self.outgoing = self.current.take();
            } else {
                // During a third artwork change, keep the dominant layer to
                // avoid stacking full-screen artwork on every D-pad repeat.
                if opacity >= 0.5 {
                    self.outgoing = self.current.take();
                }
                self.initial_opacity = 0.0;
            }
            self.current = target;
            self.started = Some(now);
        }

        let opacity = self.opacity(now);
        if opacity >= 1.0 {
            self.started = None;
            self.outgoing = None;
        }
        (self.outgoing.clone(), opacity)
    }

    fn opacity(&self, now: Instant) -> f32 {
        let Some(started) = self.started else {
            return 1.0;
        };
        let remaining = 1.0 - self.initial_opacity;
        let duration = FADE_DURATION.as_secs_f32() * remaining;
        let elapsed = now.duration_since(started).as_secs_f32();
        if elapsed >= duration {
            return 1.0;
        }
        self.initial_opacity + remaining * fast_out_slow_in(elapsed / duration)
    }
}

fn same_image(left: &Option<ImageSource>, right: &Option<ImageSource>) -> bool {
    match (left, right) {
        (Some(ImageSource::Image(left)), Some(ImageSource::Image(right))) => {
            Arc::ptr_eq(left, right)
        }
        (Some(ImageSource::Render(left)), Some(ImageSource::Render(right))) => left.id == right.id,
        (None, None) => true,
        _ => false,
    }
}

// Compose's default tween easing, cubic Bézier (0.4, 0, 0.2, 1).
fn fast_out_slow_in(progress: f32) -> f32 {
    if progress <= 0.0 {
        return 0.0;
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

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Image, ImageFormat};

    fn image(id: u8) -> Option<ImageSource> {
        Some(ImageSource::Image(Arc::new(Image::from_bytes(
            ImageFormat::Jpeg,
            vec![id],
        ))))
    }

    #[test]
    fn reversing_a_fade_keeps_the_current_blend_and_releases_the_old_layer() {
        let mut fade = HeroFade::default();
        let first = image(1);
        let second = image(2);
        let start = Instant::now();
        fade.update(first.clone(), false, start);
        let change = start + FADE_DURATION;
        fade.update(second.clone(), false, change);

        let reversal = change + Duration::from_millis(115);
        let (_, before) = fade.update(second.clone(), false, reversal);
        assert!((before - 0.776).abs() < 0.002);
        let (outgoing, after) = fade.update(first.clone(), false, reversal);
        assert!(same_image(&outgoing, &second));
        assert!((before + after - 1.0).abs() < f32::EPSILON);
        let (outgoing, settled) = fade.update(first, false, reversal + FADE_DURATION);
        assert!(outgoing.is_none());
        assert_eq!(settled, 1.0);
    }
}
