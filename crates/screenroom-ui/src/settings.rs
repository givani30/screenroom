use std::collections::BTreeMap;

use gpui::{
    BoxShadow, FontWeight, Hsla, div, linear_color_stop, linear_gradient, prelude::*, px, rems,
    rgb, rgba,
};
use screenroom_core::{
    color::AmbientPalette,
    library::{LibraryState, MediaKey, WatchlistItem},
    rows::{DEFAULT_INITIAL_ROW, RowDefinition, default_rows, reorder_row},
    tv_listings::{CatalogKind, Listing},
};

#[derive(Clone, Debug)]
pub struct Preferences {
    pub compact_ui: bool,
    pub clock24: bool,
    pub glow: bool,
    pub reduce_motion: bool,
    pub graphics_backend: String,
    pub media_cache_bytes: u64,
    pub wallpaper: String,
    pub rows: Vec<RowDefinition>,
    pub preferred_initial_row: Option<String>,
    pub hidden_listings: BTreeMap<String, i64>,
    pub library: LibraryState,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            compact_ui: false,
            clock24: true,
            glow: true,
            reduce_motion: false,
            graphics_backend: "auto".to_owned(),
            media_cache_bytes: 0,
            wallpaper: crate::wallpapers::DEFAULT_WALLPAPER_ID.to_owned(),
            rows: default_rows(),
            preferred_initial_row: Some(DEFAULT_INITIAL_ROW.to_owned()),
            hidden_listings: BTreeMap::new(),
            library: LibraryState::default(),
        }
    }
}

impl Preferences {
    pub fn reorder(&mut self, row_id: &str, forward: bool) {
        reorder_row(&mut self.rows, row_id, forward);
    }

    pub fn is_listing_hidden(&self, id: &str, played: Option<i64>) -> bool {
        self.hidden_listings
            .get(id)
            .is_some_and(|&hidden_at| played.unwrap_or(0) <= hidden_at)
    }

    pub fn hide_listing(&mut self, id: String, played: Option<i64>) {
        self.hidden_listings.insert(id, played.unwrap_or(0));
    }

    pub fn restore_hidden_listings(&mut self) {
        self.hidden_listings.clear();
    }

    pub fn add_to_watchlist(&mut self, item: WatchlistItem) -> bool {
        self.library.add_to_watchlist(item)
    }

    pub fn remove_from_watchlist(&mut self, key: &MediaKey) -> bool {
        self.library.remove_from_watchlist(key)
    }

    pub fn is_in_watchlist(&self, key: &MediaKey) -> bool {
        self.library.is_in_watchlist(key)
    }

    pub fn is_listing_in_watchlist(
        &self,
        listing: &Listing,
        matched_tmdb: Option<(CatalogKind, u64)>,
    ) -> bool {
        self.library.is_listing_in_watchlist(listing, matched_tmdb)
    }

    pub fn hide_media(&mut self, key: MediaKey) -> bool {
        self.library.hide_media(key)
    }

    pub fn unhide_media(&mut self, key: &MediaKey) -> bool {
        self.library.unhide_media(key)
    }

    pub fn is_media_hidden(&self, key: &MediaKey) -> bool {
        self.library.is_media_hidden(key)
    }

    pub fn is_listing_media_hidden(
        &self,
        listing: &Listing,
        matched_tmdb: Option<(CatalogKind, u64)>,
    ) -> bool {
        self.library.is_listing_media_hidden(listing, matched_tmdb)
    }

    pub fn restore_hidden_media(&mut self) -> usize {
        self.library.restore_hidden_media()
    }

    pub fn hidden_media_count(&self) -> usize {
        self.library.hidden_media_count()
    }

    pub fn visible_watchlist<'a>(
        &'a self,
        is_package_installed: impl Fn(&str) -> bool + 'a,
    ) -> impl Iterator<Item = &'a WatchlistItem> {
        self.library.visible_watchlist(is_package_installed)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Control {
    Favorites,
    Rows,
    Sources,
    HomeButton,
    Clock,
    Scale,
    Glow,
    ReduceMotion,
    GraphicsBackend,
    Wallpaper,
    Android,
    Credits,
    WallpaperPreset(&'static str),
    Listings,
    Refresh,
    RestoreHiddenMedia,
    RestoreHiddenListings,
    ClearMediaCache,
    ChooseHome,
    Overlay,
    Accessibility,
}

enum Trailing {
    Chevron,
    Pill {
        label: std::borrow::Cow<'static, str>,
        active: bool,
    },
}

impl Control {
    fn presentation(&self, preferences: &Preferences) -> (String, Option<String>, Trailing) {
        match self {
            Self::Favorites => (
                "Edit favorites".into(),
                Some("Pin, remove, or reorder Home apps".into()),
                Trailing::Chevron,
            ),
            Self::Rows => (
                "Home rows".into(),
                Some("Manage active rows, app channels, and TMDB feeds".into()),
                Trailing::Chevron,
            ),
            Self::Sources => (
                "Sources".into(),
                Some("TV listings and media refresh".into()),
                Trailing::Chevron,
            ),
            Self::Credits => (
                "Credits".into(),
                Some("Artwork, fonts, and data providers".into()),
                Trailing::Chevron,
            ),
            Self::HomeButton => (
                "Home button".into(),
                Some("Configure remote Home routing".into()),
                Trailing::Chevron,
            ),
            Self::Clock => (
                "Clock format".into(),
                Some("Displayed in the top-right bar".into()),
                Trailing::Pill {
                    label: if preferences.clock24 {
                        "24-hour".into()
                    } else {
                        "12-hour".into()
                    },
                    active: preferences.clock24,
                },
            ),
            Self::Scale => (
                "UI scale".into(),
                Some("Adjust density across Home and shelves".into()),
                Trailing::Pill {
                    label: if preferences.compact_ui {
                        "Compact".into()
                    } else {
                        "Standard".into()
                    },
                    active: preferences.compact_ui,
                },
            ),
            Self::Glow => (
                "Ambient glow".into(),
                Some("Artwork-adaptive lighting behind shelves".into()),
                Trailing::Pill {
                    label: if preferences.glow {
                        "On".into()
                    } else {
                        "Off".into()
                    },
                    active: preferences.glow,
                },
            ),
            Self::ReduceMotion => (
                "Reduce motion".into(),
                Some("Limit transitions and animated movement".into()),
                Trailing::Pill {
                    label: if preferences.reduce_motion {
                        "On"
                    } else {
                        "Off"
                    }
                    .into(),
                    active: preferences.reduce_motion,
                },
            ),
            Self::GraphicsBackend => (
                "Graphics backend".into(),
                Some("Takes effect after restarting Screenroom".into()),
                Trailing::Pill {
                    label: preferences.graphics_backend.to_uppercase().into(),
                    active: preferences.graphics_backend != "auto",
                },
            ),
            Self::Wallpaper => {
                let (_, name) = crate::wallpapers::set(&preferences.wallpaper);
                (
                    "Wallpaper".into(),
                    Some("Choose Home backdrop preset".into()),
                    Trailing::Pill {
                        label: name.into(),
                        active: true,
                    },
                )
            }
            Self::WallpaperPreset(id) => {
                let (set_id, name) = crate::wallpapers::set(id);
                let active = crate::wallpapers::set(&preferences.wallpaper).0 == set_id;
                (
                    name.into(),
                    Some(
                        if set_id == "earth" || set_id == "cosmos" || set_id == "monolith" {
                            "1 wallpaper".into()
                        } else {
                            format!(
                                "{} wallpapers · changes every 5 minutes",
                                crate::wallpapers::PRESETS
                                    .iter()
                                    .filter(|image| image.set == name)
                                    .count()
                            )
                        },
                    ),
                    Trailing::Pill {
                        label: if active {
                            "Active".into()
                        } else {
                            "Select".into()
                        },
                        active,
                    },
                )
            }
            Self::Android => (
                "Android Settings".into(),
                Some("Network, display, and device preferences".into()),
                Trailing::Chevron,
            ),
            Self::Listings => (
                "Allow TV listings".into(),
                Some("Read Watch Next and Android TV app channels".into()),
                Trailing::Chevron,
            ),
            Self::Refresh => (
                "Refresh media".into(),
                Some("Reload TV listings and TMDB shelves".into()),
                Trailing::Chevron,
            ),
            Self::RestoreHiddenMedia => {
                let count = preferences.hidden_media_count();
                (
                    "Restore hidden recommendations".into(),
                    Some("Show hidden TMDB and channel items again".into()),
                    Trailing::Pill {
                        label: if count > 0 {
                            format!("{count} hidden").into()
                        } else {
                            "None".into()
                        },
                        active: count > 0,
                    },
                )
            }
            Self::RestoreHiddenListings => {
                let count = preferences.hidden_listings.len();
                (
                    "Restore Continue Watching".into(),
                    Some("Show dismissed Continue Watching items again".into()),
                    Trailing::Pill {
                        label: if count > 0 {
                            format!("{count} hidden").into()
                        } else {
                            "None".into()
                        },
                        active: count > 0,
                    },
                )
            }
            Self::ClearMediaCache => (
                "Artwork and TMDB cache".into(),
                Some(format!(
                    "{} cached · select to clear",
                    format_bytes(preferences.media_cache_bytes)
                )),
                Trailing::Chevron,
            ),
            Self::ChooseHome => (
                "Choose Android Home".into(),
                Some("Select the system default launcher".into()),
                Trailing::Chevron,
            ),
            Self::Overlay => (
                "Display over other apps".into(),
                Some("Required for optional Home button fallback".into()),
                Trailing::Chevron,
            ),
            Self::Accessibility => (
                "Screenroom accessibility".into(),
                Some("Optional Home button fallback service".into()),
                Trailing::Chevron,
            ),
        }
    }

    pub fn label(&self, preferences: &Preferences) -> String {
        let (title, _, trailing) = self.presentation(preferences);
        match trailing {
            Trailing::Chevron => title,
            Trailing::Pill { label, .. } => format!("{title} · {label}"),
        }
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

const HOME_CONTROLS: &[Control] = &[
    Control::Favorites,
    Control::Rows,
    Control::Sources,
    Control::Credits,
];
const SYSTEM_CONTROLS: &[Control] = &[
    Control::HomeButton,
    Control::Clock,
    Control::Scale,
    Control::Glow,
    Control::ReduceMotion,
    Control::GraphicsBackend,
    Control::Wallpaper,
    Control::Android,
];

pub const SOURCES: &[Control] = &[
    Control::Listings,
    Control::Refresh,
    Control::RestoreHiddenMedia,
    Control::RestoreHiddenListings,
    Control::ClearMediaCache,
];
pub const HOME_BUTTON: &[Control] = &[
    Control::ChooseHome,
    Control::Overlay,
    Control::Accessibility,
];

fn composite_over_rgba(under_rgb: [f32; 3], under_a: f32, over_rgb: [f32; 3], over_a: f32) -> u32 {
    let ua = under_a.clamp(0.0, 1.0);
    let oa = over_a.clamp(0.0, 1.0);
    let out_a = oa + ua * (1.0 - oa);
    if out_a <= 1e-6 {
        return 0;
    }
    let mix_c = |u: f32, o: f32| (o * oa + u * ua * (1.0 - oa)) / out_a;
    let rgb = [
        mix_c(under_rgb[0], over_rgb[0]),
        mix_c(under_rgb[1], over_rgb[1]),
        mix_c(under_rgb[2], over_rgb[2]),
    ];
    AmbientPalette::to_rgba_u32(rgb, out_a)
}

/// Layered dark-glass surface used by Settings, All Apps, and Edit Favorites,
/// allowing the underlying Home backdrop to softly breathe through.
pub fn panel_surface(glow_rgb: [f32; 3], glow_enabled: bool, entrance: f32) -> gpui::Div {
    let t = entrance.clamp(0.0, 1.0);
    let overlay_rgb = [
        0x08 as f32 / 255.0,
        0x0b as f32 / 255.0,
        0x10 as f32 / 255.0,
    ];
    let overlay_a = 0x7a as f32 / 255.0;
    let top_color = if glow_enabled {
        rgba(composite_over_rgba(glow_rgb, 0.86, overlay_rgb, overlay_a))
    } else {
        rgba(composite_over_rgba(
            [
                0x10 as f32 / 255.0,
                0x15 as f32 / 255.0,
                0x1e as f32 / 255.0,
            ],
            0xe8 as f32 / 255.0,
            overlay_rgb,
            overlay_a,
        ))
    };
    let bottom_color = rgba(composite_over_rgba(
        [
            0x09 as f32 / 255.0,
            0x0c as f32 / 255.0,
            0x12 as f32 / 255.0,
        ],
        0xf4 as f32 / 255.0,
        overlay_rgb,
        overlay_a,
    ));
    div()
        .absolute()
        .inset_0()
        .bg(linear_gradient(
            180.0,
            linear_color_stop(top_color, 0.0),
            linear_color_stop(bottom_color, 0.55),
        ))
        .px(rems(2.75))
        .pb(rems(1.75))
        .opacity(0.20 + 0.80 * t)
        .pt(rems(1.75 + 0.5 * (1.0 - t)))
}

pub fn panel_heading(title: &str) -> gpui::Div {
    div()
        .flex_none()
        .text_size(rems(2.375))
        .line_height(rems(2.5))
        .font_family("Instrument Serif")
        .text_color(rgb(0xf6f4f0))
        .child(title.to_owned())
}

/// Centered dark-glass modal sheet with specular border and elevation shadow.
pub fn modal_dialog_frame(max_width_rem: f32, entrance: f32) -> gpui::Div {
    let t = entrance.clamp(0.0, 1.0);
    let slide_y = 10.0 * (1.0 - t);
    let shadow: Hsla = rgba(0x00000090).into();
    div()
        .relative()
        .w(rems(max_width_rem))
        .max_w(gpui::relative(0.86))
        .flex()
        .flex_col()
        .gap(rems(0.85))
        .rounded(rems(0.875))
        .bg(rgba(0x141a24f2))
        .border_1()
        .border_color(rgba(0xffffff22))
        .p(rems(1.65))
        .opacity(0.2 + 0.8 * t)
        .mt(px(slide_y))
        .shadow(vec![
            BoxShadow::new(px(0.0), px(10.0), shadow).blur_radius(px(16.0)),
        ])
}

/// Dimmed backdrop container that centers a floating modal sheet.
pub fn modal_scrim(entrance: f32) -> gpui::Div {
    let t = entrance.clamp(0.0, 1.0);
    let alpha = (0.68 * t * 255.0).round() as u32;
    div()
        .absolute()
        .inset_0()
        .bg(rgba(0x06080d00 + alpha))
        .flex()
        .items_center()
        .justify_center()
}

/// Sleek focusable action row inside floating context menus & dialogs.
pub fn dialog_action_row(label: &str, focused: bool, subtitle: Option<&str>) -> gpui::Div {
    crate::ten_foot::focusable_surface(focused, 0.5625)
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .px(rems(1.0))
        .py(rems(0.75))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(rems(0.1))
                .child(
                    div()
                        .text_size(rems(0.9375))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if focused { 0xf8f6f2 } else { 0xdde3ec }))
                        .child(label.to_owned()),
                )
                .when_some(subtitle, |col, sub| {
                    col.child(
                        div()
                            .text_size(rems(0.75))
                            .text_color(rgb(0x9ca6b6))
                            .child(sub.to_owned()),
                    )
                }),
        )
        .child(
            div()
                .text_size(rems(1.1))
                .text_color(rgb(if focused { 0xf4f2ee } else { 0x7e8a9c }))
                .child("›"),
        )
}

fn setting(
    control: Control,
    selected: &Control,
    preferences: &Preferences,
    accent_rgb: [f32; 3],
    cx: &gpui::Context<crate::Home>,
) -> impl gpui::IntoElement {
    let label = control.label(preferences);
    let focused = &control == selected;
    let (title, subtitle, trailing) = control.presentation(preferences);
    let accent = AmbientPalette::to_rgb_u32(accent_rgb);
    let contents = crate::ten_foot::focusable_surface(focused, 0.625)
        .flex()
        .items_center()
        .gap_3()
        .px(rems(1.05))
        .py(rems(0.8))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .gap(rems(0.15))
                .child(
                    div()
                        .text_size(rems(0.96875))
                        .line_height(rems(1.22))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if focused { 0xf8f6f2 } else { 0xe6ebf4 }))
                        .child(title.to_owned()),
                )
                .when_some(subtitle, |copy, subtitle| {
                    copy.child(
                        div()
                            .text_size(rems(0.75))
                            .line_height(rems(1.02))
                            .text_color(rgb(if focused { 0xbcc6d6 } else { 0x8f9aad }))
                            .child(subtitle),
                    )
                }),
        )
        .child(match trailing {
            Trailing::Chevron => div()
                .text_size(rems(1.2))
                .text_color(rgb(if focused { 0xf4f2ee } else { 0x7c889b }))
                .child("›"),
            Trailing::Pill { label, active } => div()
                .flex()
                .items_center()
                .gap(rems(0.35))
                .px(rems(0.65))
                .py(rems(0.22))
                .rounded_full()
                .border_1()
                .border_color(rgba(if active { 0xffffff28 } else { 0xffffff14 }))
                .bg(if active {
                    rgba(0xffffff1a)
                } else {
                    rgba(0x0b0f16aa)
                })
                .when(active, |pill| {
                    pill.child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(rgb(accent)))
                })
                .child(
                    div()
                        .text_size(rems(0.75))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if active { 0xf4f2ee } else { 0x9aa5b6 }))
                        .child(label),
                ),
        })
        .when(focused, |tile| tile.child(crate::focus_ring(0.625, 1.0)));

    let control_for_click = control.clone();
    crate::modal_button(label, focused, contents, cx, move |home, window, cx| {
        if home
            .settings_controls()
            .is_some_and(|(_, controls)| controls.contains(&control_for_click))
        {
            home.settings_select = control_for_click.clone();
            home.settings_key("enter", window, cx);
        }
    })
}

fn info_card(lines: impl IntoIterator<Item = String>) -> gpui::Div {
    div()
        .mt(rems(0.5))
        .max_w(rems(42.0))
        .flex()
        .flex_col()
        .gap(rems(0.45))
        .rounded(rems(0.625))
        .border_1()
        .border_color(rgba(0xffffff12))
        .bg(rgba(0x131922b8))
        .px(rems(1.1))
        .py(rems(0.95))
        .children(lines.into_iter().map(|line| {
            div()
                .text_size(rems(0.84375))
                .line_height(rems(1.3))
                .text_color(rgb(0xc4cddb))
                .child(line)
        }))
}

#[allow(clippy::too_many_arguments)]
pub fn element(
    title: &str,
    controls: &[Control],
    selected: &Control,
    preferences: &Preferences,
    scroll: &gpui::ScrollHandle,
    previews: &BTreeMap<&'static str, gpui::ImageSource>,
    glow_rgb: [f32; 3],
    accent_rgb: [f32; 3],
    entrance: f32,
    extra_lines: Vec<String>,
    cx: &gpui::Context<crate::Home>,
) -> gpui::Stateful<gpui::Div> {
    let accent = AmbientPalette::to_rgb_u32(accent_rgb);
    let is_root = title == "Settings";

    if title == "Wallpaper" {
        let id = match selected {
            Control::WallpaperPreset(id) => *id,
            _ => crate::wallpapers::DEFAULT_WALLPAPER_ID,
        };
        let image = crate::wallpapers::image_for_set(id, crate::wallpapers::current_rotation());
        return panel_surface(glow_rgb, preferences.glow, entrance)
            .id("settings-panel")
            .flex()
            .flex_col()
            .gap(rems(1.0))
            .child(panel_heading(title))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(rems(1.5))
                    .child(
                        div()
                            .id("wallpaper-list")
                            .w(gpui::relative(0.42))
                            .flex_none()
                            .overflow_y_scroll()
                            .track_scroll(scroll)
                            .flex()
                            .flex_col()
                            .gap(rems(0.6))
                            .children(controls.iter().map(|control| {
                                div().flex_none().child(setting(
                                    control.clone(),
                                    selected,
                                    preferences,
                                    accent_rgb,
                                    cx,
                                ))
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .relative()
                            .overflow_hidden()
                            .rounded(rems(0.75))
                            .child(
                                gpui::img(previews[image.id].clone())
                                    .size_full()
                                    .object_fit(gpui::ObjectFit::Cover),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .left_0()
                                    .right_0()
                                    .bg(rgba(0x080c14bb))
                                    .px(rems(1.0))
                                    .py(rems(0.7))
                                    .text_size(rems(0.85))
                                    .child(format!("{} · {}", image.set, image.name)),
                            ),
                    ),
            );
    }

    panel_surface(glow_rgb, preferences.glow, entrance)
        .id("settings-panel")
        .overflow_y_scroll()
        .track_scroll(scroll)
        .flex()
        .flex_col()
        .gap(rems(0.65))
        .child(
            div()
                .flex_none()
                .pb(rems(0.65))
                .mb(rems(0.35))
                .border_b_1()
                .border_color(rgba(0xffffff12))
                .flex()
                .flex_col()
                .gap(rems(0.2))
                .when(!is_root, |header| {
                    header.child(
                        div()
                            .text_size(rems(0.72))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(accent))
                            .child("SETTINGS"),
                    )
                })
                .child(panel_heading(title)),
        )
        .when(is_root, |panel| {
            panel
                .child(div().flex().flex_none().gap(rems(1.75)).children(
                    ["HOME", "SYSTEM & APPEARANCE"].map(|heading| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .pl(rems(0.2))
                            .pb(rems(0.15))
                            .child(crate::ten_foot::section_heading(heading))
                    }),
                ))
                .children(
                    (0..HOME_CONTROLS.len().max(SYSTEM_CONTROLS.len())).map(|row| {
                        div().flex().flex_none().gap(rems(1.75)).children(
                            [HOME_CONTROLS, SYSTEM_CONTROLS].map(|group| {
                                div().flex_1().min_w_0().when_some(
                                    group.get(row),
                                    |column, control| {
                                        column.child(setting(
                                            control.clone(),
                                            selected,
                                            preferences,
                                            accent_rgb,
                                            cx,
                                        ))
                                    },
                                )
                            }),
                        )
                    }),
                )
        })
        .when(!is_root && !controls.is_empty(), |panel| {
            panel.children(controls.iter().map(|control| {
                div().flex_none().max_w(rems(42.0)).child(
                    setting(control.clone(), selected, preferences, accent_rgb, cx)
                )
            }))
        })
        .when(title == "Credits", |panel| {
            let mut lines = vec![
                "This product uses the TMDB API but is not endorsed or certified by TMDB.".into(),
                "Digital availability data from JustWatch.".into(),
                "Artwork and titles belong to their respective providers.".into(),
                "Manrope and Instrument Serif are bundled under the SIL Open Font License.".into(),
                "Bundled wallpapers are distributed under the Unsplash License (https://unsplash.com/license).".into(),
            ];
            lines.extend(
                crate::wallpapers::PRESETS
                    .iter()
                    .map(|preset| preset.credit.to_owned()),
            );
            panel.child(info_card(lines))
        })
        .when(!extra_lines.is_empty(), |panel| {
            panel.child(info_card(extra_lines))
        })
}

impl crate::Home {
    pub fn settings_controls(&self) -> Option<(&'static str, Vec<Control>)> {
        use screenroom_core::navigation::Route;
        Some(match self.navigation.route() {
            Route::Settings => (
                "Settings",
                HOME_CONTROLS
                    .iter()
                    .chain(SYSTEM_CONTROLS)
                    .cloned()
                    .collect(),
            ),
            Route::Sources => ("Sources", SOURCES.to_vec()),
            Route::HomeButton => ("Home button", HOME_BUTTON.to_vec()),
            Route::Wallpaper => (
                "Wallpaper",
                crate::wallpapers::SETS
                    .iter()
                    .map(|(id, _)| Control::WallpaperPreset(id))
                    .collect(),
            ),
            Route::Credits => ("Credits", Vec::new()),
            _ => return None,
        })
    }

    pub fn open_settings(
        &mut self,
        route: screenroom_core::navigation::Route,
        cx: &mut gpui::Context<Self>,
    ) {
        #[cfg(target_os = "android")]
        let inspect_home = route == screenroom_core::navigation::Route::HomeButton;
        #[cfg(target_os = "android")]
        let inspect_cache = route == screenroom_core::navigation::Route::Sources;
        let is_wallpaper = route == screenroom_core::navigation::Route::Wallpaper;
        self.navigation.open(route);
        self.route_transition = Some(std::time::Instant::now());
        self.settings_select = if is_wallpaper {
            Control::WallpaperPreset(crate::wallpapers::set(&self.preferences.wallpaper).0)
        } else {
            self.settings_controls()
                .and_then(|(_, controls)| controls.into_iter().next())
                .unwrap_or(Control::Favorites)
        };
        #[cfg(target_os = "android")]
        if inspect_home {
            self.refresh_home_status(cx);
        }
        #[cfg(target_os = "android")]
        if inspect_cache {
            self.preferences.media_cache_bytes = crate::android::media_cache_size();
        }
        let index = self
            .settings_controls()
            .and_then(|(_, controls)| {
                controls
                    .iter()
                    .position(|control| *control == self.settings_select)
            })
            .unwrap_or(0);
        self.settings_scroll
            .scroll_to_item(if is_wallpaper { index } else { 0 });
        cx.notify();
    }

    pub fn home_status_lines(&self) -> Vec<String> {
        #[cfg(target_os = "android")]
        {
            let mut lines = Vec::new();
            match &self.home_status {
                Some(status) => {
                    lines.push(format!(
                        "Android Home  ·  {}",
                        status.home.as_deref().unwrap_or("Unavailable")
                    ));
                    lines.push(format!(
                        "Display over other apps  ·  {}",
                        if status.overlay { "Allowed" } else { "Off" }
                    ));
                    lines.push(format!(
                        "Screenroom accessibility  ·  {}",
                        if status.accessibility {
                            "Enabled"
                        } else {
                            "Off"
                        }
                    ));
                    if status.projectivy {
                        lines.push("Projectivy's accessibility service is enabled.".into());
                    }
                }
                None => lines.push("Home status  ·  checking".into()),
            }
            lines
        }
        #[cfg(not(target_os = "android"))]
        {
            vec!["Home status is available in the Android TV build.".into()]
        }
    }

    #[cfg(target_os = "android")]
    pub fn refresh_home_status(&mut self, cx: &mut gpui::Context<Self>) {
        if self.home_status_task.is_some() {
            return;
        }
        let request = cx
            .background_executor()
            .spawn(async { crate::android::home_status() });
        self.home_status_task = Some(cx.spawn(async move |home, cx| {
            let status = request.await;
            let _ = home.update(cx, |home, cx| {
                home.home_status = status;
                home.home_status_task = None;
                cx.notify();
            });
        }));
    }

    pub fn settings_key(
        &mut self,
        key: &str,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        use screenroom_core::navigation::Route;
        let Some((_, controls)) = self.settings_controls() else {
            return;
        };
        if controls.is_empty() {
            let mut offset = self.settings_scroll.offset();
            match key {
                "up" => offset.y = (offset.y + px(64.0)).min(px(0.0)),
                "down" => {
                    offset.y = (offset.y - px(64.0)).max(-self.settings_scroll.max_offset().y)
                }
                _ => {}
            }
            self.settings_scroll.set_offset(offset);
            if key == "escape" {
                self.navigation.back();
                self.route_transition = Some(std::time::Instant::now());
                self.settings_select = Control::Credits;
                self.settings_scroll.scroll_to_item(0);
                cx.notify();
            }
            cx.notify();
            return;
        }
        let index = controls
            .iter()
            .position(|control| *control == self.settings_select)
            .unwrap_or(0);
        let root = self.navigation.route() == &Route::Settings;
        match key {
            "up" | "down" | "left" | "right" if root => {
                let (column, row) = if index < HOME_CONTROLS.len() {
                    (0, index)
                } else {
                    (1, index - HOME_CONTROLS.len())
                };
                let groups = [HOME_CONTROLS, SYSTEM_CONTROLS];
                let destination = match key {
                    "left" => groups[0][row.min(groups[0].len() - 1)].clone(),
                    "right" => groups[1][row.min(groups[1].len() - 1)].clone(),
                    "up" => groups[column][row.saturating_sub(1)].clone(),
                    _ => groups[column][(row + 1).min(groups[column].len() - 1)].clone(),
                };
                self.settings_select = destination;
            }
            "up" => self.settings_select = controls[index.saturating_sub(1)].clone(),
            "down" => self.settings_select = controls[(index + 1).min(controls.len() - 1)].clone(),
            "left" | "right" => {}
            "escape" => {
                let previous = match self.navigation.route() {
                    Route::Sources => Control::Sources,
                    Route::HomeButton => Control::HomeButton,
                    Route::Wallpaper => Control::Wallpaper,
                    Route::Credits => Control::Credits,
                    _ => Control::Favorites,
                };
                self.navigation.back();
                self.route_transition = Some(std::time::Instant::now());
                self.settings_select = previous;
                if self.navigation.route() == &Route::Home {
                    self.maybe_match_focused_media(window, cx);
                }
            }
            "enter" => match self.settings_select.clone() {
                Control::Favorites => self.open_drawer(Route::EditFavorites, window, cx),
                Control::Rows => self.open_home_rows(cx),
                Control::Sources => self.open_settings(Route::Sources, cx),
                Control::HomeButton => self.open_settings(Route::HomeButton, cx),
                Control::Wallpaper => self.open_settings(Route::Wallpaper, cx),
                Control::Credits => self.open_settings(Route::Credits, cx),
                Control::WallpaperPreset(id) => {
                    self.preferences.wallpaper = id.to_owned();
                    self.apply_settings(window, cx);
                }
                Control::Clock => {
                    self.preferences.clock24 = !self.preferences.clock24;
                    self.apply_settings(window, cx);
                }
                Control::Scale => {
                    self.preferences.compact_ui = !self.preferences.compact_ui;
                    self.apply_settings(window, cx);
                }
                Control::Glow => {
                    self.preferences.glow = !self.preferences.glow;
                    self.apply_settings(window, cx);
                }
                Control::ReduceMotion => {
                    self.preferences.reduce_motion = !self.preferences.reduce_motion;
                    self.apply_settings(window, cx);
                }
                Control::GraphicsBackend => {
                    self.preferences.graphics_backend =
                        match self.preferences.graphics_backend.as_str() {
                            "auto" => "vulkan".to_owned(),
                            "vulkan" => "gles".to_owned(),
                            _ => "auto".to_owned(),
                        };
                    self.apply_settings(window, cx);
                }
                Control::RestoreHiddenMedia => {
                    if self.preferences.restore_hidden_media() > 0 {
                        self.apply_settings(window, cx);
                    }
                }
                Control::RestoreHiddenListings => {
                    if !self.preferences.hidden_listings.is_empty() {
                        self.preferences.restore_hidden_listings();
                        self.apply_settings(window, cx);
                    }
                }
                #[cfg(target_os = "android")]
                Control::ClearMediaCache => {
                    if crate::android::clear_media_cache() {
                        self.preferences.media_cache_bytes = 0;
                        self.catalog.invalidate_rows();
                        self.apply_settings(window, cx);
                    }
                }
                #[cfg(target_os = "android")]
                Control::Android => crate::android::open_settings(),
                #[cfg(target_os = "android")]
                Control::Listings => crate::android::request_listings_permission(),
                #[cfg(target_os = "android")]
                Control::Refresh => {
                    self.refresh_listings(window, cx);
                    self.catalog.invalidate_rows();
                    self.ensure_nearby_tmdb_rows(true, window, cx);
                }
                #[cfg(target_os = "android")]
                control => crate::android::open_home_setting(control),
                #[cfg(not(target_os = "android"))]
                _ => {}
            },
            _ => return,
        }
        if let Some((_, controls)) = self.settings_controls()
            && let Some(index) = controls
                .iter()
                .position(|control| *control == self.settings_select)
        {
            let scroll_index = if self.navigation.route() == &Route::Settings {
                let row = index.checked_sub(HOME_CONTROLS.len()).unwrap_or(index);
                if row == 0 { 0 } else { row + 2 }
            } else if self.navigation.route() == &Route::Wallpaper {
                index
            } else {
                index + 1
            };
            self.settings_scroll.scroll_to_item(scroll_index);
        }
        cx.notify();
    }

    pub(crate) fn apply_settings(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        #[cfg(target_os = "android")]
        crate::android::save_settings(&self.preferences);
        self.sync_clock(cx);
        self.sync_wallpaper(cx);
        self.sync_shelves();
        #[cfg(target_os = "android")]
        self.ensure_nearby_tmdb_rows(false, window, cx);
        #[cfg(not(target_os = "android"))]
        let _ = window;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Preferences, composite_over_rgba};

    #[test]
    fn composite_over_rgba_precomposites_panel_overlay() {
        let out = composite_over_rgba([0.0, 0.0, 0.0], 1.0, [1.0, 1.0, 1.0], 0.5);
        assert_eq!(out & 0xff, 255);
        let r = (out >> 24) & 0xff;
        assert!((127..=128).contains(&r), "unexpected red channel: {r}");

        let transparent_under = composite_over_rgba([1.0, 0.0, 0.0], 0.0, [0.0, 1.0, 0.0], 0.5);
        assert_eq!(transparent_under, 0x00ff0080);
    }

    #[test]
    fn hidden_listings_stay_hidden_until_played_advances_or_restored() {
        let mut prefs = Preferences::default();
        prefs.hide_listing("watch-next:1".into(), Some(1_000));
        assert!(prefs.is_listing_hidden("watch-next:1", Some(1_000)));
        assert!(prefs.is_listing_hidden("watch-next:1", Some(900)));
        assert!(prefs.is_listing_hidden("watch-next:1", None));
        assert!(!prefs.is_listing_hidden("watch-next:1", Some(2_000)));

        prefs.hide_listing("stremio:2".into(), None);
        assert!(prefs.is_listing_hidden("stremio:2", None));

        prefs.restore_hidden_listings();
        assert!(!prefs.is_listing_hidden("watch-next:1", Some(1_000)));
        assert!(!prefs.is_listing_hidden("stremio:2", None));
    }

    #[test]
    fn preferences_watchlist_and_hidden_media_helpers_delegate() {
        use screenroom_core::library::{MediaKey, WatchlistItem};
        use screenroom_core::tv_listings::CatalogKind;

        let mut prefs = Preferences::default();
        let key = MediaKey::tmdb(CatalogKind::Movie, 693134);
        assert!(prefs.add_to_watchlist(WatchlistItem::Tmdb {
            kind: CatalogKind::Movie,
            tmdb_id: 693134,
            title: "Dune: Part Two".into(),
            year: Some(2024),
            backdrop_path: None,
            card_backdrop_path: None,
            poster_path: None,
            overview: None,
            saved_at: 1,
        }));
        assert!(prefs.is_in_watchlist(&key));
        assert_eq!(prefs.visible_watchlist(|_| true).count(), 1);

        assert!(prefs.hide_media(key.clone()));
        assert!(!prefs.is_in_watchlist(&key));
        assert!(prefs.is_media_hidden(&key));
        assert_eq!(prefs.hidden_media_count(), 1);

        assert!(prefs.unhide_media(&key));
        assert!(!prefs.is_media_hidden(&key));

        prefs.hide_media(key.clone());
        assert_eq!(prefs.restore_hidden_media(), 1);
        assert_eq!(prefs.hidden_media_count(), 0);
    }
}
