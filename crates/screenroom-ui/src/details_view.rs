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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DetailsAction {
    ResumeListing { id: String, publisher: String },
    PlayStremio,
    LaunchProvider { label: String, package: String },
    WatchTrailer { youtube_key: String },
    ToggleWatchlist { in_watchlist: bool },
    ToggleHide { hidden: bool },
}

impl DetailsAction {
    pub fn is_utility(&self) -> bool {
        matches!(
            self,
            Self::WatchTrailer { .. } | Self::ToggleWatchlist { .. } | Self::ToggleHide { .. }
        )
    }

    pub fn label(&self, is_primary: bool) -> String {
        match self {
            Self::ResumeListing { publisher, .. } => format!("▶  Resume in {publisher}"),
            Self::PlayStremio => "▶  Play in Stremio".into(),
            Self::LaunchProvider { label, .. } => {
                if is_primary {
                    format!("▶  Watch on {label}")
                } else {
                    label.clone()
                }
            }
            Self::WatchTrailer { .. } | Self::ToggleWatchlist { .. } | Self::ToggleHide { .. } => {
                self.icon_glyph().to_owned()
            }
        }
    }

    pub fn icon_glyph(&self) -> &'static str {
        match self {
            Self::WatchTrailer { .. } => "▶",
            Self::ToggleWatchlist { in_watchlist: true } => "✓",
            Self::ToggleWatchlist {
                in_watchlist: false,
            } => "+",
            Self::ToggleHide { .. } => "×",
            Self::ResumeListing { .. } | Self::PlayStremio | Self::LaunchProvider { .. } => "▶",
        }
    }

    pub fn caption(&self) -> String {
        match self {
            Self::WatchTrailer { .. } => "Watch Trailer".into(),
            Self::ToggleWatchlist { in_watchlist: true } => "In Watchlist — press to remove".into(),
            Self::ToggleWatchlist {
                in_watchlist: false,
            } => "Add to Watchlist".into(),
            Self::ToggleHide { hidden: true } => "Unhide from shelves".into(),
            Self::ToggleHide { hidden: false } => "Hide from shelves".into(),
            Self::ResumeListing { .. } | Self::PlayStremio | Self::LaunchProvider { .. } => {
                self.label(false)
            }
        }
    }

    pub fn is_active_toggle(&self) -> bool {
        matches!(
            self,
            Self::ToggleWatchlist { in_watchlist: true } | Self::ToggleHide { hidden: true }
        )
    }
}

pub(crate) struct DetailsModel {
    pub eyebrow: String,
    pub title: String,
    pub metadata_parts: Vec<String>,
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
        .bg(rgb(crate::theme::BASE_BACKGROUND))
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
    // into the single opaque backdrop.wgsl pass along with the bottom dissolve
    // sentinel quad below.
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

    // Bottom dissolve into canvas — also serves as the exact sentinel quad
    // matched by backdrop.rs (`details_mode == true`) on Android Vulkan.
    let root = root.child(div().absolute().inset_0().bg(linear_gradient(
        180.0,
        linear_color_stop(rgba(0x0a0d1300), 0.30),
        linear_color_stop(rgb(crate::theme::BASE_BACKGROUND), 1.0),
    )));

    root.child(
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
                            .font_family(crate::theme::SERIF_FONT)
                            .text_size(rems(title_rem))
                            .line_height(rems(title_rem * 1.04))
                            .text_color(rgb(0xf6f4f0))
                            .child(model.title.clone()),
                    )
                    .when(!model.metadata_parts.is_empty(), |copy| {
                        copy.child(
                            div()
                                .flex_none()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_x(rems(0.85))
                                .gap_y(rems(0.25))
                                .children(model.metadata_parts.iter().map(|part| {
                                    let is_rating = part.starts_with('★');
                                    div()
                                        .flex_none()
                                        .text_size(rems(0.9375))
                                        .font_weight(if is_rating {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(if is_rating {
                                            rgb(0xf2d07b)
                                        } else {
                                            rgb(0xd4dce8)
                                        })
                                        .child(part.clone())
                                })),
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
                    .child({
                        let playback_actions: Vec<(usize, &DetailsAction)> = model
                            .actions
                            .iter()
                            .enumerate()
                            .filter(|(_, action)| !action.is_utility())
                            .collect();
                        let utility_actions: Vec<(usize, &DetailsAction)> = model
                            .actions
                            .iter()
                            .enumerate()
                            .filter(|(_, action)| action.is_utility())
                            .collect();
                        let has_playback = !playback_actions.is_empty();
                        let has_utility = !utility_actions.is_empty();
                        let focused_caption = model
                            .actions
                            .get(model.selected_action)
                            .filter(|action| action.is_utility())
                            .map(DetailsAction::caption);

                        div()
                            .flex_none()
                            .mt(rems(1.1))
                            .pb(rems(0.25))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(rems(0.75))
                                    .children(playback_actions.into_iter().enumerate().map(
                                        |(pos, (index, action))| {
                                            let focused = index == model.selected_action;
                                            let primary = pos == 0;
                                            let label = action.label(primary);
                                            let button =
                                                action_pill(&label, primary, focused, shadow_hsla);
                                            crate::modal_button(
                                                format!("details-action-{index}"),
                                                focused,
                                                button,
                                                cx,
                                                move |home, window, cx| {
                                                    home.activate_details_action(index, window, cx);
                                                },
                                            )
                                        },
                                    ))
                                    .when(has_playback && has_utility, |row| {
                                        row.child(
                                            div()
                                                .flex_none()
                                                .w(px(1.0))
                                                .h(rems(1.5))
                                                .bg(rgba(0xffffff24)),
                                        )
                                    })
                                    .when(has_utility, |row| {
                                        row.child(
                                            div()
                                                .flex_none()
                                                .flex()
                                                .items_center()
                                                .gap(rems(0.55))
                                                .children(utility_actions.into_iter().map(
                                                    |(index, action)| {
                                                        let focused =
                                                            index == model.selected_action;
                                                        let active = action.is_active_toggle();
                                                        let button = action_icon_circle(
                                                            action.icon_glyph(),
                                                            active,
                                                            focused,
                                                            accent,
                                                            shadow_hsla,
                                                        );
                                                        crate::modal_button(
                                                            format!("details-action-{index}"),
                                                            focused,
                                                            button,
                                                            cx,
                                                            move |home, window, cx| {
                                                                home.activate_details_action(
                                                                    index, window, cx,
                                                                );
                                                            },
                                                        )
                                                    },
                                                )),
                                        )
                                    })
                                    .when(model.loading && !has_playback, |row| {
                                        row.child(
                                            div()
                                                .text_size(rems(0.8125))
                                                .text_color(rgba(0xaeb8c899))
                                                .child("Checking playback options…"),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .h(rems(1.25))
                                    .mt(rems(0.35))
                                    .text_size(rems(0.8125))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgba(0xd0d9e6b8))
                                    .when_some(focused_caption, |line, caption| {
                                        line.child(caption)
                                    }),
                            )
                    }),
            )
            .when_some(poster, |row, poster| {
                row.child(
                    div()
                        .flex_none()
                        .rounded(rems(0.75))
                        .border_1()
                        .border_color(rgba(0xffffff1a))
                        .shadow(vec![
                            BoxShadow::new(px(0.0), px(10.0), shadow_hsla).blur_radius(px(14.0)),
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
        .px(rems(if primary { 1.25 } else { 1.05 }))
        .py(rems(0.625))
        .rounded_full()
        .text_size(rems(0.9375))
        .font_weight(FontWeight::SEMIBOLD)
        .border_1();

    if focused {
        base.bg(rgb(0xf4f2ee))
            .text_color(rgb(crate::theme::BASE_BACKGROUND))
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

fn action_icon_circle(
    glyph: &str,
    active: bool,
    focused: bool,
    accent: u32,
    shadow_hsla: Hsla,
) -> gpui::Div {
    let base = div()
        .size(rems(2.75))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .text_size(rems(1.05))
        .font_weight(FontWeight::SEMIBOLD)
        .border_1();

    if focused {
        base.bg(rgb(0xf4f2ee))
            .text_color(rgb(crate::theme::BASE_BACKGROUND))
            .border_color(rgb(0xffffff))
            .shadow(vec![
                BoxShadow::new(px(0.0), px(5.0), shadow_hsla).blur_radius(px(10.0)),
            ])
            .child(glyph.to_owned())
    } else if active {
        base.bg(rgba(0xeef2f824))
            .text_color(rgb(accent))
            .border_color(rgb(accent))
            .child(glyph.to_owned())
    } else {
        base.bg(rgba(0x161c26cc))
            .text_color(rgba(0xe2e8f2d8))
            .border_color(rgba(0xffffff22))
            .child(glyph.to_owned())
    }
}
