//! Shared Cinematic Media Details presentation used on both Android TV and Linux.
//!
//! Designed as a natural expansion of the Home hero: preserves the already-decoded
//! hero backdrop, carries the artwork's ambient palette, keeps generous negative
//! space, and places a prominent primary playback CTA plus installed streaming
//! providers directly beneath the synopsis.

use gpui::{
    BoxShadow, Context, FontWeight, Hsla, ImageSource, ObjectFit, ScrollHandle, Window, div, img,
    linear_color_stop, linear_gradient, prelude::*, px, rems, rgb, rgba,
};
use screenroom_core::color::AmbientPalette;

use crate::Home;

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DetailsAction {
    ResumeListing { id: String, publisher: String },
    PlayStremio,
    LaunchProvider { label: String, package: String },
    WatchTrailer { youtube_key: String },
    Back,
}

impl DetailsAction {
    pub fn label(&self) -> String {
        match self {
            Self::ResumeListing { publisher, .. } => format!("▶  Resume in {publisher}"),
            Self::PlayStremio => "▶  Open in Stremio".into(),
            Self::LaunchProvider { label, .. } => format!("Open in {label}"),
            Self::WatchTrailer { .. } => "▶  Watch Trailer".into(),
            Self::Back => "‹  Back".into(),
        }
    }

    pub fn is_primary(&self) -> bool {
        matches!(self, Self::ResumeListing { .. } | Self::PlayStremio)
    }
}

pub(crate) struct DetailsModel {
    pub eyebrow: String,
    pub title: String,
    pub metadata: String,
    pub tagline: Option<String>,
    pub overview: Option<String>,
    pub loading: bool,
    pub actions: Vec<DetailsAction>,
    pub selected_action: usize,
    pub palette: AmbientPalette,
    pub glow_enabled: bool,
    pub entrance: f32,
}

pub(crate) fn render(
    model: DetailsModel,
    backdrop: ImageSource,
    poster: Option<ImageSource>,
    scroll: &ScrollHandle,
    window: &Window,
    cx: &Context<Home>,
) -> gpui::Div {
    let viewport = window.viewport_size();
    let poster_width = px((viewport.height.as_f32() * 0.39).clamp(140.0, 224.0));
    let title_rem = if viewport.height < px(450.0) {
        2.75
    } else if model.title.chars().count() > 26 {
        3.0
    } else {
        3.625
    };
    let t = model.entrance.clamp(0.0, 1.0);
    let slide_y = 10.0 * (1.0 - t);
    let accent = AmbientPalette::to_rgb_u32(model.palette.accent);
    let glow_rgb = model.palette.glow_tint;
    let shadow_hsla: Hsla = rgba(AmbientPalette::to_rgba_u32(model.palette.shadow, 0.72)).into();

    #[cfg(target_os = "android")]
    gpui_wgpu::set_screenroom_backdrop_style(gpui_wgpu::ScreenroomBackdropStyle {
        glow_rgb,
        glow_strength: if model.glow_enabled { 0.40 } else { 0.0 },
        left_scrim_strength: 0.0,
        left_scrim_width: 0.62,
        details_mode: true,
    });

    let root = div()
        .absolute()
        .inset_0()
        .bg(rgb(0x0a0d13))
        .overflow_hidden()
        .child(
            img(backdrop)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover),
        );

    // On Linux (non-Android), paint the left editorial readability vignette and
    // ambient bottom wash as GPUI gradients; on Android Vulkan they are fused
    // into the single opaque backdrop.wgsl pass along with the bottom dissolve.
    #[cfg(not(target_os = "android"))]
    let root = root
        .child(div().absolute().inset_0().bg(linear_gradient(
            90.0,
            linear_color_stop(rgba(0x0a0d13f5), 0.12),
            linear_color_stop(rgba(0x0a0d1352), 0.88),
        )))
        .when(model.glow_enabled, |view| {
            view.child(div().absolute().inset_0().bg(linear_gradient(
                180.0,
                linear_color_stop(rgba(AmbientPalette::to_rgba_u32(glow_rgb, 0.0)), 0.25),
                linear_color_stop(rgba(AmbientPalette::to_rgba_u32(glow_rgb, 0.40)), 0.85),
            )))
        });

    root
        // Bottom dissolve into canvas
        .child(div().absolute().inset_0().bg(linear_gradient(
            180.0,
            linear_color_stop(rgba(0x0a0d1300), 0.30),
            linear_color_stop(rgb(0x0a0d13), 1.0),
        )))
        .child(
            div()
                .relative()
                .size_full()
                .opacity(0.18 + 0.82 * t)
                .pt(px(slide_y))
                .px(rems(3.0))
                .py(rems(2.25))
                .flex()
                .items_center()
                .justify_between()
                .gap(rems(2.75))
                .child(
                    div()
                        .id("details-copy")
                        .track_scroll(scroll)
                        .flex_1()
                        .min_w_0()
                        .max_w(rems(36.0))
                        .max_h_full()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(rems(0.65))
                        .child(
                            div()
                                .flex_none()
                                .text_size(rems(0.75))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(accent))
                                .child(model.eyebrow.to_uppercase()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .font_family("Instrument Serif")
                                .text_size(rems(title_rem))
                                .line_height(rems(title_rem * 1.04))
                                .text_color(rgb(0xf6f4f0))
                                .child(model.title.clone()),
                        )
                        .when(!model.metadata.is_empty(), |copy| {
                            copy.child(
                                div()
                                    .flex_none()
                                    .text_size(rems(0.9375))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(0xd4dce8))
                                    .child(model.metadata.clone()),
                            )
                        })
                        .when_some(model.tagline.as_ref(), |copy, tagline| {
                            copy.child(
                                div()
                                    .flex_none()
                                    .mt(rems(0.15))
                                    .text_size(rems(0.9375))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgba(0xe6ebf4b8))
                                    .child(tagline.clone()),
                            )
                        })
                        .when_some(model.overview.as_ref(), |copy, overview| {
                            copy.child(
                                div()
                                    .flex_none()
                                    .mt(rems(0.25))
                                    .max_w(rems(34.0))
                                    .text_size(rems(0.96875))
                                    .line_height(rems(1.56))
                                    .text_color(rgba(0xd0d9e6d8))
                                    .child(overview.clone()),
                            )
                        })
                        .child(
                            div()
                                .flex_none()
                                .mt(rems(1.1))
                                .pb(rems(0.5))
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(rems(0.75))
                                .children(model.actions.iter().enumerate().map(
                                    |(index, action)| {
                                        let focused = index == model.selected_action;
                                        let label = action.label();
                                        let primary = action.is_primary()
                                            || (index == 0
                                                && !matches!(action, DetailsAction::Back));
                                        let button =
                                            action_pill(&label, primary, focused, shadow_hsla);
                                        crate::modal_button(
                                            label,
                                            focused,
                                            button,
                                            cx,
                                            move |home, window, cx| {
                                                home.activate_details_action(index, window, cx);
                                            },
                                        )
                                    },
                                ))
                                .when(model.loading && model.actions.len() <= 1, |row| {
                                    row.child(
                                        div()
                                            .text_size(rems(0.8125))
                                            .text_color(rgba(0xaeb8c899))
                                            .child("Checking playback options…"),
                                    )
                                }),
                        ),
                )
                .when_some(poster, |row, poster| {
                    row.child(
                        div()
                            .flex_none()
                            .rounded(rems(0.75))
                            .border_1()
                            .border_color(rgba(0xffffff1a))
                            .shadow(vec![
                                BoxShadow::new(px(0.0), px(10.0), shadow_hsla)
                                    .blur_radius(px(14.0)),
                            ])
                            .overflow_hidden()
                            .child(
                                img(poster)
                                    .w(poster_width)
                                    .h(poster_width * 1.5)
                                    .object_fit(ObjectFit::Cover),
                            ),
                    )
                }),
        )
}

fn action_pill(label: &str, primary: bool, focused: bool, shadow_hsla: Hsla) -> gpui::Div {
    let base = div()
        .px(rems(1.25))
        .py(rems(0.625))
        .rounded_full()
        .text_size(rems(0.9375))
        .font_weight(FontWeight::SEMIBOLD)
        .border_1();

    if focused {
        base.bg(rgb(0xf4f2ee))
            .text_color(rgb(0x0a0d13))
            .border_color(rgb(0xffffff))
            .shadow(vec![
                BoxShadow::new(px(0.0), px(5.0), shadow_hsla).blur_radius(px(10.0)),
            ])
            .child(label.to_owned())
    } else if primary {
        base.bg(rgba(0xeef2f824))
            .text_color(rgb(0xf4f2ee))
            .border_color(rgba(0xeef2f852))
            .child(label.to_owned())
    } else {
        base.bg(rgba(0x161c26cc))
            .text_color(rgba(0xe2e8f2d8))
            .border_color(rgba(0xffffff1e))
            .child(label.to_owned())
    }
}
