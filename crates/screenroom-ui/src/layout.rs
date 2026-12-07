//! Shared layout measurements for shelf cards and the app drawer.

pub const APP_CARD_WIDTH_REM: f32 = 7.875;
pub const MEDIA_CARD_WIDTH_REM: f32 = 12.375;
pub const SHELF_CARD_GAP_REM: f32 = 0.875;
pub const CARD_CORNER_RADIUS_REM: f32 = 0.5625;
pub const CARD_ASPECT_WIDTH: f32 = 16.0;
pub const CARD_ASPECT_HEIGHT: f32 = 9.0;

pub const MEDIA_SCRIM_START_FRACTION: f32 = 0.42;
pub const MEDIA_SCRIM_MAX_ALPHA: u8 = 0xd8;
#[cfg(any(target_os = "android", test))]
pub const MEDIA_CORNER_RADIUS_RATIO: f32 = CARD_CORNER_RADIUS_REM / MEDIA_CARD_WIDTH_REM;

pub const DRAWER_HORIZONTAL_CHROME_REM: f32 = 5.5;
pub const DRAWER_COLUMN_GAP_REM: f32 = 0.95;
pub const DRAWER_TILE_MAX_WIDTH_REM: f32 = 9.8;

pub const fn card_height_rem(width_rem: f32) -> f32 {
    width_rem * CARD_ASPECT_HEIGHT / CARD_ASPECT_WIDTH
}

pub fn drawer_columns(viewport_width_px: f32, rem_px: f32) -> usize {
    let rem_px = rem_px.max(1.0);
    let available = (viewport_width_px - rem_px * DRAWER_HORIZONTAL_CHROME_REM).max(0.0);
    ((available + rem_px * DRAWER_COLUMN_GAP_REM)
        / (rem_px * (DRAWER_TILE_MAX_WIDTH_REM + DRAWER_COLUMN_GAP_REM)))
        .floor()
        .max(1.0) as usize
}

pub fn drawer_tile_max_width_px(viewport_width_px: f32, rem_px: f32, columns: usize) -> f32 {
    let columns = columns.max(1);
    let gaps_rem =
        DRAWER_HORIZONTAL_CHROME_REM + DRAWER_COLUMN_GAP_REM * columns.saturating_sub(1) as f32;
    ((viewport_width_px - rem_px.max(1.0) * gaps_rem) / columns as f32)
        .max(0.0)
        .min(DRAWER_TILE_MAX_WIDTH_REM * rem_px.max(1.0))
}

#[cfg(test)]
mod tests {
    use super::{DRAWER_TILE_MAX_WIDTH_REM, drawer_columns, drawer_tile_max_width_px};

    #[test]
    fn drawer_columns_and_tile_width_share_one_geometry() {
        for width in [960.0, 1280.0, 1920.0] {
            let rem = 16.0;
            let columns = drawer_columns(width, rem);
            let tile_width = drawer_tile_max_width_px(width, rem, columns);
            assert!(columns >= 1);
            assert!(tile_width <= DRAWER_TILE_MAX_WIDTH_REM * rem + 0.01);
            let next_width = drawer_tile_max_width_px(width, rem, columns + 1);
            assert!(next_width <= tile_width);
        }
    }
}
