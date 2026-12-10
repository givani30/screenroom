//! Shared UI tokens: base colors, font families, and rem-scale helpers.

/// The launcher's near-black background color, shared by scrims, veils, and
/// gradient fades across the UI and the baked tile sprites.
pub(crate) const BASE_BACKGROUND: u32 = 0x0a0d13;

/// RGB channels of the baked media-card bottom scrim (matches
/// `BASE_BACKGROUND`). Only consumed by the Android tile-baking path.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) const BAKE_SCRIM_RGB: [u32; 3] = [0x12, 0x0c, 0x09];

/// RGB channels of the baked unfocused app-banner veil. Only consumed by the
/// Android tile-baking path.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) const BAKE_VEIL_RGB: [u32; 3] = [0x13, 0x0d, 0x0a];

/// Editorial serif display font family, loaded in [`crate::open_home`].
pub(crate) const SERIF_FONT: &str = "Instrument Serif";

/// The base sans-serif UI font family, loaded in [`crate::open_home`].
pub(crate) const UI_FONT: &str = "Manrope";

/// The base rem size in pixels; compact mode scales the whole UI down.
pub(crate) fn rem_px(compact_ui: bool) -> f32 {
    if compact_ui { 14.4 } else { 16.0 }
}

/// Vertical pitch of the Settings rail items, in pixels.
pub(crate) fn rail_item_pitch(compact_ui: bool) -> f32 {
    3.2 * rem_px(compact_ui)
}
