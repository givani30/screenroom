//! Reusable focus and typography primitives for remote-first 10-foot layouts.

use gpui::{
    BoxShadow, FontWeight, Hsla, ImageSource, ObjectFit, div, img, prelude::*, px, rems, rgb, rgba,
};
use screenroom_core::color::AmbientPalette;

/// A large, high-contrast surface that reads clearly at television distance.
pub(crate) fn focusable_surface(focused: bool, radius_rem: f32) -> gpui::Div {
    let shadow: Hsla = rgba(0x00000066).into();
    div()
        .relative()
        .rounded(rems(radius_rem))
        .border_1()
        .border_color(rgba(if focused { 0xeef3fbe0 } else { 0xffffff12 }))
        .bg(if focused {
            rgba(0x222b3ae8)
        } else {
            rgba(0x141a24c4)
        })
        .when(focused, |surface| {
            surface.shadow(vec![
                BoxShadow::new(px(0.0), px(5.0), shadow).blur_radius(px(10.0)),
            ])
        })
}

/// Large, quiet section label shared by settings and drawer-like surfaces.
pub(crate) fn section_heading(label: &str) -> gpui::Div {
    div()
        .text_size(rems(0.75))
        .line_height(rems(1.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0x9ca6b6))
        .child(label.to_owned())
}

/// Uppercase accent eyebrow above Editorial Split headings.
pub(crate) fn section_eyebrow(label: &str, accent_rgb: [f32; 3]) -> gpui::Div {
    let accent = AmbientPalette::to_rgb_u32(accent_rgb);
    div()
        .text_size(rems(0.8125))
        .line_height(rems(1.05))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(accent))
        .child(label.to_uppercase())
}

/// Editorial Instrument Serif display heading for the right stage and drawers.
pub(crate) fn editorial_heading(title: &str) -> gpui::Div {
    div()
        .text_size(rems(2.375))
        .line_height(rems(2.55))
        .font_family(crate::theme::SERIF_FONT)
        .text_color(rgb(0xf6f4f0))
        .child(title.to_owned())
}

/// Hairline resting row that elevates to a crisp 10-foot focus ring or accent reorder ring.
pub(crate) fn hairline_row(focused: bool, reordering: bool, accent_rgb: [f32; 3]) -> gpui::Div {
    let shadow: Hsla = rgba(0x00000088).into();
    let accent_fill = AmbientPalette::to_rgba_u32(accent_rgb, 0.16);
    let accent_border = AmbientPalette::to_rgb_u32(accent_rgb);

    div()
        .relative()
        .rounded(rems(0.75))
        .px(rems(1.0))
        .py(rems(0.85))
        .flex()
        .items_center()
        .justify_between()
        .gap(rems(1.0))
        .when(reordering, |row| {
            row.bg(rgba(accent_fill))
                .border_2()
                .border_color(rgb(accent_border))
                .shadow(vec![
                    BoxShadow::new(px(0.0), px(8.0), shadow).blur_radius(px(16.0)),
                ])
        })
        .when(!reordering && focused, |row| {
            row.bg(rgb(0x202938))
                .shadow(vec![
                    BoxShadow::new(px(0.0), px(8.0), shadow).blur_radius(px(14.0)),
                ])
                .child(crate::focus_ring(0.75, 1.0))
        })
        .when(!reordering && !focused, |row| {
            row.border_b_1().border_color(rgba(0xffffff16))
        })
}

/// Tactile 44x24 pill toggle switch.
pub(crate) fn tactile_switch(on: bool, accent_rgb: [f32; 3]) -> gpui::Div {
    let track_bg = if on {
        AmbientPalette::to_rgba_u32(accent_rgb, 0.36)
    } else {
        0xffffff24
    };
    let track_border = if on {
        AmbientPalette::to_rgba_u32(accent_rgb, 0.92)
    } else {
        0xffffff29
    };
    div()
        .relative()
        .flex_none()
        .w(px(44.0))
        .h(px(24.0))
        .rounded_full()
        .border_1()
        .border_color(rgba(track_border))
        .bg(rgba(track_bg))
        .child(
            div()
                .absolute()
                .top(px(2.0))
                .left(px(if on { 22.0 } else { 2.0 }))
                .w(px(18.0))
                .h(px(18.0))
                .rounded_full()
                .bg(rgb(if on { 0xf6f4f0 } else { 0x9aa7ba })),
        )
}

/// Status pill with optional active accent dot.
pub(crate) fn status_pill(label: &str, active: bool, accent_rgb: [f32; 3]) -> gpui::Div {
    let accent = AmbientPalette::to_rgb_u32(accent_rgb);
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(rems(0.4))
        .px(rems(0.72))
        .py(rems(0.24))
        .rounded_full()
        .border_1()
        .border_color(rgba(if active { 0xffffff38 } else { 0xffffff1a }))
        .bg(if active {
            rgba(0xffffff1e)
        } else {
            rgba(0x0a0d13b2)
        })
        .when(active, |pill| {
            pill.child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(rgb(accent)))
        })
        .child(
            div()
                .text_size(rems(0.8125))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if active { 0xf6f4f0 } else { 0x9aa7ba }))
                .child(label.to_owned()),
        )
}

/// Inline `‹ value ›` cycler pill.
pub(crate) fn cycler_pill(value: &str, focused: bool) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(rems(0.5))
        .px(rems(0.75))
        .py(rems(0.25))
        .rounded_full()
        .bg(rgba(if focused { 0xffffff29 } else { 0xffffff12 }))
        .text_size(rems(0.875))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(if focused { 0xf8f6f2 } else { 0xc8d2e0 }))
        .child(
            div()
                .text_color(rgba(if focused { 0xf8f6f2f2 } else { 0xc8d2e073 }))
                .child("‹"),
        )
        .child(value.to_owned())
        .child(
            div()
                .text_color(rgba(if focused { 0xf8f6f2f2 } else { 0xc8d2e073 }))
                .child("›"),
        )
}

/// Compact badge next to row titles (e.g., "Starting row").
pub(crate) fn accent_badge(label: &str, accent: bool, accent_rgb: [f32; 3]) -> gpui::Div {
    let accent_color = AmbientPalette::to_rgb_u32(accent_rgb);
    div()
        .flex_none()
        .px(rems(0.6))
        .py(rems(0.12))
        .rounded_full()
        .bg(rgba(if accent { 0xffffff21 } else { 0xffffff14 }))
        .text_size(rems(0.75))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(if accent { accent_color } else { 0xc8d2e0 }))
        .child(label.to_uppercase())
}

pub(crate) enum SourceBadgeKind<'a> {
    SystemFavorites,
    SystemWatchlist,
    SystemWatchNext,
    Tmdb,
    App { label: &'a str, color: u32 },
}

/// Source/provider 36x36 icon badge matching Editorial Split v2.
pub(crate) fn source_icon_badge(kind: SourceBadgeKind<'_>, accent_rgb: [f32; 3]) -> gpui::Div {
    let accent = AmbientPalette::to_rgb_u32(accent_rgb);
    let base = div()
        .flex_none()
        .w(px(36.0))
        .h(px(36.0))
        .rounded(rems(0.5))
        .flex()
        .items_center()
        .justify_center();

    match kind {
        SourceBadgeKind::SystemFavorites => base
            .bg(rgba(0xffffff14))
            .border_1()
            .border_color(rgba(0xffffff1a))
            .text_size(rems(0.875))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(accent))
            .child("⊞"),
        SourceBadgeKind::SystemWatchlist => base
            .bg(rgba(0xffffff14))
            .border_1()
            .border_color(rgba(0xffffff1a))
            .text_size(rems(0.875))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(accent))
            .child("★"),
        SourceBadgeKind::SystemWatchNext => base
            .bg(rgba(0xffffff14))
            .border_1()
            .border_color(rgba(0xffffff1a))
            .text_size(rems(0.875))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(accent))
            .child("▶"),
        SourceBadgeKind::Tmdb => base
            .bg(rgb(0x0d253f))
            .border_1()
            .border_color(rgba(0x01b4e459))
            .text_size(rems(0.58))
            .font_weight(FontWeight::EXTRA_BOLD)
            .text_color(rgb(0x90cea1))
            .child("TMDB"),
        SourceBadgeKind::App { label, color } => {
            let mark: String = label
                .chars()
                .find(|c| c.is_alphanumeric())
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "A".to_owned());
            base.bg(rgb(color))
                .border_1()
                .border_color(rgba(0xffffff26))
                .text_size(rems(0.875))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xffffff))
                .child(mark)
        }
    }
}

/// Deterministic muted cinema badge color from a package or label string.
pub(crate) fn badge_color_for_id(id: &str) -> u32 {
    const PALETTE: &[u32] = &[
        0x6b46c1, 0xc53030, 0x0284c7, 0xca8a04, 0x15803d, 0x4338ca, 0xea580c, 0x0f766e,
    ];
    let hash = id.bytes().fold(5381u32, |acc, b| {
        acc.wrapping_mul(33).wrapping_add(b as u32)
    });
    PALETTE[(hash as usize) % PALETTE.len()]
}

/// Renders the real app banner/icon when available, falling back to a letter badge.
pub(crate) fn app_artwork_badge(
    artwork: Option<&crate::AppArtwork>,
    label: &str,
    id: &str,
    accent_rgb: [f32; 3],
) -> gpui::Div {
    if let Some(art) = artwork {
        if art.banner {
            return div()
                .flex_none()
                .w(px(56.0))
                .h(px(32.0))
                .rounded(rems(0.42))
                .overflow_hidden()
                .border_1()
                .border_color(rgba(0xffffff1f))
                .child(
                    img(ImageSource::Image(art.image.clone()))
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                );
        }
        return div()
            .flex_none()
            .w(px(36.0))
            .h(px(36.0))
            .rounded(rems(0.5))
            .overflow_hidden()
            .bg(rgba(0xffffff10))
            .border_1()
            .border_color(rgba(0xffffff1f))
            .p(px(3.0))
            .child(
                img(ImageSource::Image(art.image.clone()))
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );
    }
    source_icon_badge(
        SourceBadgeKind::App {
            label,
            color: badge_color_for_id(id),
        },
        accent_rgb,
    )
}
