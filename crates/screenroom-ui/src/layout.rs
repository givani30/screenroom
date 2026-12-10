//! Shared layout measurements for shelf cards and the app drawer.

pub const APP_CARD_WIDTH_REM: f32 = 7.875;
pub const MEDIA_CARD_WIDTH_REM: f32 = 12.375;
pub const SHELF_CARD_GAP_REM: f32 = 0.875;
pub const CARD_CORNER_RADIUS_REM: f32 = 0.5625;
pub const CARD_ASPECT_WIDTH: f32 = 16.0;
pub const CARD_ASPECT_HEIGHT: f32 = 9.0;

pub const HERO_HEIGHT_FRACTION: f32 = 0.41;
pub const HERO_MIN_HEIGHT_PX: f32 = 168.0;
pub const SHELF_ROW_TOP_PAD_REM: f32 = 0.20;
pub const SHELF_HEADING_LINE_HEIGHT_REM: f32 = 1.25;
pub const SHELF_CARDS_TOP_PAD_REM: f32 = 0.45;
pub const SHELF_CARDS_BOTTOM_PAD_REM: f32 = 1.05;

pub const MEDIA_SCRIM_START_FRACTION: f32 = 0.42;
pub const MEDIA_SCRIM_MAX_ALPHA: u8 = 0xd8;
pub const APP_BANNER_UNFOCUSED_VEIL_ALPHA: f32 = 0.18;
#[cfg(any(target_os = "android", test))]
pub const MEDIA_CORNER_RADIUS_RATIO: f32 = CARD_CORNER_RADIUS_REM / MEDIA_CARD_WIDTH_REM;
#[cfg(any(target_os = "android", test))]
pub const APP_CORNER_RADIUS_RATIO: f32 = CARD_CORNER_RADIUS_REM / APP_CARD_WIDTH_REM;

pub const DRAWER_HORIZONTAL_CHROME_REM: f32 = 6.2;
pub const DRAWER_COLUMN_GAP_REM: f32 = 0.95;
pub const DRAWER_TILE_MAX_WIDTH_REM: f32 = 9.8;

/// Search results grid: the page panel pads 2.75rem on each side, cards are
/// media-card sized, and columns follow the viewport like the app drawer.
pub const SEARCH_PANEL_HORIZONTAL_CHROME_REM: f32 = 5.5;
pub const SEARCH_CARD_WIDTH_REM: f32 = MEDIA_CARD_WIDTH_REM;
pub const SEARCH_COLUMN_GAP_REM: f32 = 0.75;

pub const fn card_height_rem(width_rem: f32) -> f32 {
    width_rem * CARD_ASPECT_HEIGHT / CARD_ASPECT_WIDTH
}

#[cfg(test)]
pub const fn shelf_row_height_rem(card_width_rem: f32) -> f32 {
    SHELF_ROW_TOP_PAD_REM
        + SHELF_HEADING_LINE_HEIGHT_REM
        + SHELF_CARDS_TOP_PAD_REM
        + card_height_rem(card_width_rem)
        + SHELF_CARDS_BOTTOM_PAD_REM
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
    ((viewport_width_px - rem_px.max(1.0) * gaps_rem) / columns as f32).max(0.0)
}

/// Columns of wrapped search-result cards across the viewport width.
pub fn search_columns(viewport_width_px: f32, rem_px: f32) -> usize {
    let rem_px = rem_px.max(1.0);
    let available = (viewport_width_px - rem_px * SEARCH_PANEL_HORIZONTAL_CHROME_REM).max(0.0);
    ((available + rem_px * SEARCH_COLUMN_GAP_REM)
        / (rem_px * (SEARCH_CARD_WIDTH_REM + SEARCH_COLUMN_GAP_REM)))
        .floor()
        .max(1.0) as usize
}

/// Offset along one scroll axis that brings a focused child into view with
/// `margin` clearance on both viewport ends. Children larger than the viewport
/// (plus margins) align to the leading margin, like children scrolled out
/// beyond it; children already in view keep the current offset.
pub fn focus_axis_offset(
    viewport_start: gpui::Pixels,
    viewport_end: gpui::Pixels,
    child_start: gpui::Pixels,
    child_end: gpui::Pixels,
    child_size: gpui::Pixels,
    current: gpui::Pixels,
    margin: gpui::Pixels,
) -> gpui::Pixels {
    if child_size + margin * 2.0 > viewport_end - viewport_start
        || child_start + current < viewport_start + margin
    {
        viewport_start + margin - child_start
    } else if child_end + current > viewport_end - margin {
        viewport_end - margin - child_end
    } else {
        current
    }
}

#[cfg(test)]
mod tests {
    use super::{
        APP_CARD_WIDTH_REM, DRAWER_TILE_MAX_WIDTH_REM, HERO_HEIGHT_FRACTION, HERO_MIN_HEIGHT_PX,
        MEDIA_CARD_WIDTH_REM, SHELF_CARDS_TOP_PAD_REM, SHELF_HEADING_LINE_HEIGHT_REM,
        SHELF_ROW_TOP_PAD_REM, drawer_columns, drawer_tile_max_width_px, focus_axis_offset,
        shelf_row_height_rem,
    };
    use gpui::px;

    #[test]
    fn focus_axis_offset_reveals_child_with_margin_clearance() {
        // Viewport [0, 1000), margin 36, child [200, 300).
        let f = |start: f32, end: f32, current: f32| {
            focus_axis_offset(
                px(0.0),
                px(1000.0),
                px(start),
                px(end),
                px(end - start),
                px(current),
                px(36.0),
            )
        };
        // Already in view: offset unchanged.
        assert_eq!(f(200.0, 300.0, 0.0), px(0.0));
        // Scrolled out above the leading margin: align child to the margin.
        assert_eq!(f(20.0, 120.0, 0.0), px(16.0));
        // Scrolled past the trailing margin: align child's end to the margin.
        assert_eq!(f(900.0, 990.0, 0.0), px(-26.0));
        // Child bigger than the viewport: align to the leading margin even
        // though it also crosses the trailing edge.
        assert_eq!(f(50.0, 1100.0, 0.0), px(-14.0));
    }

    #[test]
    fn drawer_columns_and_tile_width_share_one_geometry() {
        for width in [960.0, 1280.0, 1920.0] {
            let rem = 16.0;
            let columns = drawer_columns(width, rem);
            let tile_width = drawer_tile_max_width_px(width, rem, columns);
            assert!(columns >= 1);
            assert!(tile_width >= DRAWER_TILE_MAX_WIDTH_REM * rem - 0.01);
            let next_width = drawer_tile_max_width_px(width, rem, columns + 1);
            assert!(next_width <= tile_width);
        }
    }

    #[test]
    fn third_row_never_orphans_its_heading_on_16_by_9_viewport() {
        let viewport_height_px: f32 = 540.0;
        let rem_px: f32 = 16.0;
        let hero_height_px = (viewport_height_px * HERO_HEIGHT_FRACTION).max(HERO_MIN_HEIGHT_PX);
        let shelf_viewport_rem = (viewport_height_px - hero_height_px) / rem_px;
        let heading_plus_pad_rem =
            SHELF_ROW_TOP_PAD_REM + SHELF_HEADING_LINE_HEIGHT_REM + SHELF_CARDS_TOP_PAD_REM;

        // (Media, Favorites) or (Favorites, Media): 3rd row card tops peek cleanly (>= 0.6 rem).
        let mixed_two_rows =
            shelf_row_height_rem(MEDIA_CARD_WIDTH_REM) + shelf_row_height_rem(APP_CARD_WIDTH_REM);
        let remaining_mixed = shelf_viewport_rem - mixed_two_rows;
        assert!(
            remaining_mixed >= heading_plus_pad_rem + 0.6,
            "expected >= 0.6 rem of 3rd-row cards below heading, got remaining={remaining_mixed:.3}"
        );

        // (Media, Media): 3rd row stays cleanly below the fold (heading does not peek).
        let media_two_rows = 2.0 * shelf_row_height_rem(MEDIA_CARD_WIDTH_REM);
        let remaining_media = shelf_viewport_rem - media_two_rows;
        assert!(
            remaining_media <= SHELF_ROW_TOP_PAD_REM,
            "expected 3rd-row heading below fold (<= {SHELF_ROW_TOP_PAD_REM}), got remaining={remaining_media:.3}"
        );
    }
}
