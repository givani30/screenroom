use std::time::{Duration, Instant};

use crate::same_image;

use gpui::{
    Context, ImageSource, IntoElement, ObjectFit, Pixels, Render, Size, Window, div, img,
    linear_color_stop, linear_gradient, prelude::*, px, rgb, rgba,
};
use screenroom_core::{
    color::AmbientPalette,
    motion::{ColorLerp, MotionTokens, Spring2D, fast_out_slow_in},
};

const FADE_DURATION: Duration = MotionTokens::HERO_FADE;
const FIRST_FRAME_LEAD: Duration = MotionTokens::FRAME_LEAD;
const PARALLAX_PAD: f32 = 24.0;
const PARALLAX_MAX_X: f32 = 16.0;
const PARALLAX_MAX_Y: f32 = 10.0;

/// One layer can be omitted for paired Home profiling on the TV.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum OmitLayer {
    None,
    Backdrop,
    Tint,
    Foreground,
}

pub(crate) fn omitted_layer() -> OmitLayer {
    #[cfg(target_os = "android")]
    {
        static MODE: std::sync::OnceLock<OmitLayer> = std::sync::OnceLock::new();
        *MODE.get_or_init(|| {
            unsafe extern "C" {
                fn __system_property_get(
                    name: *const std::ffi::c_char,
                    value: *mut std::ffi::c_char,
                ) -> i32;
            }
            let mut value = [0u8; 92]; // Android PROP_VALUE_MAX, including NUL.
            let len = unsafe {
                __system_property_get(c"debug.screenroom.omit".as_ptr(), value.as_mut_ptr().cast())
            }
            .max(0) as usize;
            // A negative return would otherwise index out of bounds.
            match &value[..len.min(value.len())] {
                b"backdrop" => OmitLayer::Backdrop,
                b"tint" => OmitLayer::Tint,
                b"foreground" => OmitLayer::Foreground,
                _ => OmitLayer::None,
            }
        })
    }
    #[cfg(not(target_os = "android"))]
    {
        OmitLayer::None
    }
}

pub(crate) struct HeroBackdrop {
    fallback: ImageSource,
    target: Option<ImageSource>,
    size: Size<Pixels>,
    fade: HeroFade,
    parallax: Spring2D,
    ambient_glow: ColorLerp,
    glow_enabled: bool,
    media_mode: bool,
    reduce_motion: bool,
}

impl HeroBackdrop {
    pub fn new(fallback: ImageSource, initial_palette: AmbientPalette) -> Self {
        Self {
            fallback,
            target: None,
            size: Size::default(),
            fade: HeroFade::default(),
            parallax: Spring2D::parallax(),
            ambient_glow: ColorLerp::new(initial_palette.glow_tint, MotionTokens::AMBIENT_COLOR),
            glow_enabled: true,
            media_mode: false,
            reduce_motion: false,
        }
    }

    /// Replaces the fallback image and returns the replaced one so the caller
    /// can release its GPU texture (`window.drop_image`); `None` when the new
    /// fallback equals the current one and nothing changed.
    pub fn set_fallback(
        &mut self,
        fallback: ImageSource,
        palette: AmbientPalette,
        cx: &mut Context<Self>,
    ) -> Option<ImageSource> {
        if same_image(&Some(self.fallback.clone()), &Some(fallback.clone())) {
            return None;
        }
        let replaced = std::mem::replace(&mut self.fallback, fallback);
        if self.target.is_none() {
            let now = Instant::now();
            let reduce_motion = self.reduce_motion || cx.reduce_motion();
            let glow_target = if self.glow_enabled {
                palette.glow_tint
            } else {
                AmbientPalette::neutral().glow_tint
            };
            self.ambient_glow
                .retarget(glow_target, now, FIRST_FRAME_LEAD, reduce_motion);
        }
        cx.notify();
        Some(replaced)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_state(
        &mut self,
        target: Option<ImageSource>,
        size: Size<Pixels>,
        parallax_target: (f32, f32),
        palette: AmbientPalette,
        glow_enabled: bool,
        media_mode: bool,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        self.reduce_motion = reduce_motion;
        let reduce_motion = self.reduce_motion || cx.reduce_motion();
        let px_target = (
            parallax_target.0.clamp(-PARALLAX_MAX_X, PARALLAX_MAX_X),
            parallax_target.1.clamp(-PARALLAX_MAX_Y, PARALLAX_MAX_Y),
        );
        let prev_parallax = self.parallax.target();
        let parallax_changed = (prev_parallax.0 - px_target.0).abs() > 0.1
            || (prev_parallax.1 - px_target.1).abs() > 0.1;
        let glow_target = if glow_enabled {
            palette.glow_tint
        } else {
            AmbientPalette::neutral().glow_tint
        };
        let image_changed = !same_image(&self.target, &target);
        let size_changed = self.size != size;
        let mode_changed = self.glow_enabled != glow_enabled || self.media_mode != media_mode;

        self.ambient_glow
            .retarget(glow_target, now, FIRST_FRAME_LEAD, reduce_motion);
        if parallax_changed {
            self.parallax.retarget(px_target.0, px_target.1, now);
        }

        if size_changed
            || image_changed
            || mode_changed
            || parallax_changed
            || !self.ambient_glow.is_settled()
        {
            self.size = size;
            self.glow_enabled = glow_enabled;
            self.media_mode = media_mode;
            if image_changed {
                if target.is_none() {
                    self.fade = HeroFade::default();
                }
                self.target = target;
            }
            cx.notify();
        }
    }
}

impl Render for HeroBackdrop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let reduce_motion = self.reduce_motion || cx.reduce_motion();
        let (previous, opacity) =
            self.fade
                .update_with_lead(self.target.clone(), reduce_motion, now, FIRST_FRAME_LEAD);
        let (ox, oy) = if reduce_motion {
            self.parallax.snap(0.0, 0.0);
            (0.0, 0.0)
        } else {
            self.parallax.sample(now, FIRST_FRAME_LEAD, false)
        };
        let ox = ox.clamp(-PARALLAX_MAX_X, PARALLAX_MAX_X);
        let oy = oy.clamp(-PARALLAX_MAX_Y, PARALLAX_MAX_Y);
        let live_glow = self
            .ambient_glow
            .sample(now, FIRST_FRAME_LEAD, reduce_motion);

        if opacity < 1.0 || !self.parallax.is_settled() || !self.ambient_glow.is_settled() {
            window.request_animation_frame();
        }

        #[cfg(target_os = "android")]
        {
            let glow_strength = if self.glow_enabled {
                if self.media_mode { 0.42 } else { 0.24 }
            } else {
                0.0
            };
            let left_scrim_strength = if self.media_mode { 0.72 } else { 0.0 };
            gpui_wgpu::set_screenroom_backdrop_style(gpui_wgpu::ScreenroomBackdropStyle {
                glow_rgb: live_glow,
                glow_strength,
                left_scrim_strength,
                left_scrim_width: 0.62,
                details_mode: false,
            });
        }

        let base = previous
            .or_else(|| (self.target.is_none() || opacity < 1.0).then(|| self.fallback.clone()));
        let width = self.size.width;
        let height = self.size.height;
        let layer = |image, opacity| {
            img(image)
                .absolute()
                .left(px(-PARALLAX_PAD + ox))
                .top(px(-PARALLAX_PAD + oy))
                .w(width + px(PARALLAX_PAD * 2.0))
                .h(height + px(PARALLAX_PAD * 2.0))
                .object_fit(ObjectFit::Cover)
                .opacity(opacity)
        };
        let tint = if self.target.is_some() {
            0x0a0d1333
        } else {
            0x0a0d13a6
        };

        let container = div()
            .absolute()
            .top_0()
            .left_0()
            .w(width)
            .h(height)
            .overflow_hidden()
            .when(omitted_layer() != OmitLayer::Backdrop, |backdrop| {
                backdrop
                    .when_some(base, |backdrop, image| backdrop.child(layer(image, 1.0)))
                    .when_some(self.target.clone(), |backdrop, image| {
                        backdrop.child(layer(image, opacity))
                    })
            });

        // On Linux (non-Android), mirror the fused Vulkan shader's ambient glow
        // and left editorial readability scrim using GPUI gradients so desktop
        // previews closely match the TV output. On Android Vulkan these are
        // folded into the single opaque backdrop.wgsl draw pass.
        #[cfg(not(target_os = "android"))]
        let container = container
            .when(
                omitted_layer() != OmitLayer::Tint && self.glow_enabled,
                |backdrop| {
                    let strength = if self.media_mode { 0.42 } else { 0.24 };
                    backdrop.child(div().absolute().inset_0().bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba(AmbientPalette::to_rgba_u32(live_glow, 0.0)), 0.1),
                        linear_color_stop(
                            rgba(AmbientPalette::to_rgba_u32(live_glow, strength)),
                            0.88,
                        ),
                    )))
                },
            )
            .when(
                omitted_layer() != OmitLayer::Tint && self.media_mode,
                |backdrop| {
                    backdrop.child(div().absolute().inset_0().bg(linear_gradient(
                        90.0,
                        linear_color_stop(rgba(0x0a0d13b8), 0.0),
                        linear_color_stop(rgba(0x0a0d1300), 0.62),
                    )))
                },
            );

        container.when(omitted_layer() != OmitLayer::Tint, |backdrop| {
            backdrop.child(div().absolute().inset_0().bg(linear_gradient(
                180.0,
                linear_color_stop(rgba(tint), 0.0),
                linear_color_stop(rgb(crate::theme::BASE_BACKGROUND), 1.0),
            )))
        })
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
    #[cfg(test)]
    pub fn update(
        &mut self,
        target: Option<ImageSource>,
        reduce_motion: bool,
        now: Instant,
    ) -> (Option<ImageSource>, f32) {
        self.update_with_lead(target, reduce_motion, now, Duration::ZERO)
    }

    pub fn update_with_lead(
        &mut self,
        target: Option<ImageSource>,
        reduce_motion: bool,
        now: Instant,
        lead: Duration,
    ) -> (Option<ImageSource>, f32) {
        if reduce_motion || target.is_none() {
            self.current = target;
            self.outgoing = None;
            self.started = None;
            return (None, 1.0);
        }

        let sample = now + lead;
        if !same_image(&target, &self.current) {
            let opacity = self.opacity(sample);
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

        let opacity = self.opacity(sample);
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

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Image, ImageFormat};
    use std::sync::Arc;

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

        let reversal = change + Duration::from_millis(130);
        let (_, before) = fade.update(second.clone(), false, reversal);
        assert!((before - 0.776).abs() < 0.002);
        let (outgoing, after) = fade.update(first.clone(), false, reversal);
        assert!(same_image(&outgoing, &second));
        assert!((before + after - 1.0).abs() < f32::EPSILON);
        let (outgoing, settled) = fade.update(first, false, reversal + FADE_DURATION);
        assert!(outgoing.is_none());
        assert_eq!(settled, 1.0);
    }

    #[test]
    fn first_frame_lead_advances_initial_fade_and_reverses_continuously() {
        let mut fade = HeroFade::default();
        let first = image(1);
        let second = image(2);
        let start = Instant::now();
        fade.update_with_lead(first.clone(), false, start, FIRST_FRAME_LEAD);

        let change = start + FADE_DURATION;
        let (_, frame1) = fade.update_with_lead(second.clone(), false, change, FIRST_FRAME_LEAD);
        assert!(frame1 > 0.0 && frame1 < 0.25, "frame1={frame1}");

        let reversal = change + Duration::from_millis(100);
        let (_, before) = fade.update_with_lead(second.clone(), false, reversal, FIRST_FRAME_LEAD);
        let (outgoing, after) = fade.update_with_lead(first, false, reversal, FIRST_FRAME_LEAD);
        assert!(same_image(&outgoing, &second));
        assert!((before + after - 1.0).abs() < 0.05);
    }
}
