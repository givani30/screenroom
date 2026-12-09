//! Reusable focus and typography primitives for remote-first 10-foot layouts.

use gpui::{BoxShadow, Hsla, div, prelude::*, px, rems, rgb, rgba};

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
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(0x9ca6b6))
        .child(label.to_owned())
}
