use std::sync::Arc;

use gpui::{
    BoxShadow, Context, Entity, Hsla, ImageSource, ObjectFit, Render, ScrollHandle, Window, div,
    img, linear_color_stop, linear_gradient, prelude::*, px, rems, rgb, rgba,
};
use screenroom_core::{color::AmbientPalette, navigation::Focus};

use crate::{FocusElevation, Home, ShelfRowKind, layout};

pub(crate) fn same_image(left: &Option<ImageSource>, right: &Option<ImageSource>) -> bool {
    match (left, right) {
        (Some(ImageSource::Image(left)), Some(ImageSource::Image(right))) => {
            Arc::ptr_eq(left, right)
        }
        (Some(ImageSource::Render(left)), Some(ImageSource::Render(right))) => left.id == right.id,
        (None, None) => true,
        _ => false,
    }
}

pub(crate) fn focus_elevation_for(
    springs: &[FocusElevation],
    row_id: &str,
    item_id: &str,
) -> Option<f32> {
    springs
        .iter()
        .find(|entry| matches!(&entry.focus, Focus::Shelf { row, item: Some(item) } if row == row_id && item == item_id))
        .map(|entry| entry.spring.position())
}

pub(crate) fn focus_elevation(springs: &[FocusElevation], target: &Focus) -> Option<f32> {
    springs
        .iter()
        .find(|entry| &entry.focus == target)
        .map(|entry| entry.spring.position())
}

/// The focused-card illumination and ring, with intensity driven by the focus
/// elevation spring value (0 when unfocused, 1 when settled, overshoot clamped).
pub(crate) fn focus_ring(radius: f32, fraction: f32) -> gpui::Div {
    let fraction = fraction.clamp(0.0, 1.0);
    let ring_alpha = (0.96 * fraction * 255.0).round() as u32;
    let glow_alpha = (0.11 * fraction * 255.0).round() as u32;
    div()
        .absolute()
        .inset_0()
        .rounded(rems(radius))
        .border_2()
        .border_color(rgba(0xf6f9ff00 + ring_alpha))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(rgba(0xffffff00 + glow_alpha), 0.0),
            linear_color_stop(rgba(0xffffff00), 1.0),
        ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CardKind {
    App,
    AppBanner,
    Media,
    Action,
}

pub(crate) struct ShelfCard {
    label: String,
    kind: CardKind,
    artwork: Option<ImageSource>,
    progress: Option<f32>,
}

impl Render for ShelfCard {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        card(
            &self.label,
            false,
            self.kind,
            self.artwork.clone(),
            self.progress,
            None,
            0.0,
            AmbientPalette::neutral().shadow,
            window.rem_size().as_f32(),
            window.scale_factor().max(1.0),
        )
    }
}

pub(crate) struct CachedShelfCard {
    pub(crate) content: Entity<ShelfCard>,
    pub(crate) frame: u64,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn card(
    label: &str,
    focused: bool,
    kind: CardKind,
    artwork: Option<ImageSource>,
    progress: Option<f32>,
    source_badge: Option<&str>,
    elevation: f32,
    shadow_rgb: [f32; 3],
    rem_px: f32,
    scale_factor: f32,
) -> impl IntoElement {
    let (width, media) = match kind {
        CardKind::App | CardKind::AppBanner | CardKind::Action => {
            (layout::APP_CARD_WIDTH_REM, false)
        }
        CardKind::Media => (layout::MEDIA_CARD_WIDTH_REM, true),
    };
    let height = layout::card_height_rem(width);
    let t = elevation.clamp(0.0, 1.05);
    let has_artwork = artwork.is_some();
    let show_label = media || !has_artwork || matches!(kind, CardKind::Action);
    let media_title_opacity = if media && has_artwork {
        (1.0 - t * 1.15).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let baked_tile = cfg!(target_os = "android")
        && (media || matches!(kind, CardKind::AppBanner))
        && matches!(artwork, Some(ImageSource::Render(_)));
    let unfocused = (1.0 - t.clamp(0.0, 1.0)).clamp(0.0, 1.0);

    let face = div()
        .relative()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .when(!matches!(kind, CardKind::Action), |card| card.size_full())
        .when(matches!(kind, CardKind::Action), |card| {
            card.h(rems(2.5)).px_3().flex_none()
        })
        .when(!baked_tile, |card| {
            card.rounded(rems(layout::CARD_CORNER_RADIUS_REM))
                .bg(rgb(if focused { 0x262d38 } else { 0x181d26 }))
        })
        .when_some(artwork, |card, artwork| {
            if media || matches!(kind, CardKind::AppBanner) {
                let fit = if media {
                    ObjectFit::Cover
                } else {
                    ObjectFit::Contain
                };
                card.child(
                    img(artwork)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .when(!baked_tile, |img| {
                            img.rounded(rems(layout::CARD_CORNER_RADIUS_REM))
                        })
                        .object_fit(fit),
                )
            } else {
                card.child(img(artwork).size(rems(2.5)))
            }
        })
        .when(
            matches!(kind, CardKind::AppBanner) && unfocused > 0.01 && !(baked_tile && t <= 0.002),
            |card| {
                let veil_alpha =
                    (layout::APP_BANNER_UNFOCUSED_VEIL_ALPHA * unfocused * 255.0).round() as u32;
                card.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(rems(layout::CARD_CORNER_RADIUS_REM))
                        .bg(rgba(0x0a0d1300 + veil_alpha)),
                )
            },
        )
        .when(media && !baked_tile, |card| {
            card.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(rems(layout::CARD_CORNER_RADIUS_REM))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba(0x090c1200), layout::MEDIA_SCRIM_START_FRACTION),
                        linear_color_stop(
                            rgba(u32::from(layout::MEDIA_SCRIM_MAX_ALPHA) | 0x090c1200),
                            1.0,
                        ),
                    )),
            )
        })
        .when(t > 0.05, |card| {
            card.when_some(source_badge, |card, badge| {
                card.child(
                    div()
                        .absolute()
                        .top(rems(0.45))
                        .left(rems(0.5))
                        .px(rems(0.42))
                        .py(rems(0.12))
                        .rounded(rems(0.25))
                        .bg(rgba(0x0a0d13b8))
                        .text_size(rems(0.625))
                        .line_height(rems(0.85))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(0xe6ebf4))
                        .opacity(t.clamp(0.0, 1.0))
                        .child(badge.to_owned()),
                )
            })
        })
        .when(
            show_label && (media_title_opacity > 0.01 || progress.is_some()),
            |card| {
                card.child(
                    div()
                        .min_w_0()
                        .when(!matches!(kind, CardKind::Action), |copy| copy.w_full())
                        .px(rems(0.625))
                        .text_size(rems(0.875))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .when(media, |copy| copy.absolute().bottom(rems(0.55)))
                        .when(!media, |copy| copy.text_center())
                        .when(media_title_opacity > 0.01, |copy| {
                            copy.child(
                                div()
                                    .truncate()
                                    .when(media_title_opacity < 0.99, |title| {
                                        title.opacity(media_title_opacity)
                                    })
                                    .child(label.to_owned()),
                            )
                        })
                        .when_some(progress, |copy, fraction| {
                            copy.child(
                                div()
                                    .mt(rems(0.3))
                                    .h(px(3.0))
                                    .w_full()
                                    .rounded_full()
                                    .bg(rgba(0xffffff33))
                                    .child(
                                        div()
                                            .h_full()
                                            .w(gpui::relative(fraction.clamp(0.0, 1.0)))
                                            .rounded_full()
                                            .bg(rgba(0xf0e9dee6)),
                                    ),
                            )
                        }),
                )
            },
        )
        .when(t > 0.002, |card| {
            card.child(focus_ring(layout::CARD_CORNER_RADIUS_REM, t))
        });

    if matches!(kind, CardKind::Action) {
        return face.into_any_element();
    }

    if t <= 0.002 {
        return div()
            .relative()
            .flex_none()
            .w(rems(width))
            .h(rems(height))
            .child(face)
            .into_any_element();
    }

    let scale = scale_factor.max(1.0);
    let snap_rem = |val_rem: f32| px((val_rem * rem_px * scale).round() / scale);
    let expand_x = width * 0.025 * t;
    let expand_y = height * 0.025 * t;
    let lift_y = 0.14 * t;
    let shadow_alpha = ((t - 0.18) / 0.82).clamp(0.0, 1.0);
    let card_shadow: Hsla =
        rgba(AmbientPalette::to_rgba_u32(shadow_rgb, 0.72 * shadow_alpha)).into();

    div()
        .relative()
        .flex_none()
        .w(rems(width))
        .h(rems(height))
        .child(
            div()
                .absolute()
                .left(snap_rem(-expand_x))
                .right(snap_rem(-expand_x))
                .top(snap_rem(-expand_y - lift_y))
                .bottom(snap_rem(-expand_y + lift_y))
                .rounded(rems(layout::CARD_CORNER_RADIUS_REM))
                .when(shadow_alpha > 0.01, |el| {
                    el.shadow(vec![
                        BoxShadow::new(px(0.0), px(5.0 * t), card_shadow)
                            .blur_radius(px(8.0 * t))
                            .spread_radius(px(1.0 * t)),
                    ])
                })
                .child(face),
        )
        .into_any_element()
}

impl Home {
    pub(crate) fn shelf_card_window(
        is_favorites: bool,
        scroll: Option<&ScrollHandle>,
        window: &Window,
    ) -> (f32, std::ops::Range<usize>) {
        let card_width = if is_favorites {
            layout::APP_CARD_WIDTH_REM
        } else {
            layout::MEDIA_CARD_WIDTH_REM
        };
        let row_width = (window.viewport_size().width - window.rem_size() * 4.5).max(px(0.0));
        let offset = scroll.map_or(px(0.0), |scroll| -scroll.offset().x);
        let stride = window.rem_size() * (card_width + layout::SHELF_CARD_GAP_REM);
        let first = ((offset / stride).floor() as usize).saturating_sub(2);
        let end = (((offset + row_width) / stride).ceil() as usize).saturating_add(2);
        (card_width, first..end)
    }

    #[allow(unused_variables)]
    pub(crate) fn render_shelves(
        &mut self,
        live_shadow: [f32; 3],
        shelf_card_frame: u64,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let rem_px = window.rem_size().as_f32();
        let scale_factor = window.scale_factor().max(1.0);
        let focus = self.navigation.focus().clone();
        let trailing_space = self
            .shelves
            .items
            .len()
            .checked_sub(1)
            .and_then(|last| {
                let viewport_h = self.shelves.scroll.bounds().size.height;
                let last_h = self.shelves.scroll.bounds_for_item(last)?.size.height;
                (viewport_h > px(0.0) && last_h > px(0.0))
                    .then(|| (viewport_h - last_h).max(px(0.0)))
            })
            .unwrap_or(window.rem_size() * 12.0);
        div()
            .id("home-shelves")
            .when(
                crate::hero::omitted_layer() == crate::hero::OmitLayer::Foreground,
                |shelves| shelves.invisible(),
            )
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            // 1.75 rem left + 0.5 rem inner scroll padding aligns cards
            // and headings to 2.25 rem, while rows bleed cleanly to the
            // right screen edge without an artificial cutoff line.
            .pl(rems(1.75))
            .pr_0()
            .pb(rems(1.5))
            .overflow_y_scroll()
            .track_scroll(&self.shelves.scroll)
            .children(
                self.shelves
                    .items
                    .iter()
                    .enumerate()
                    .map(|(shelf_index, shelf)| {
                        let meta = self.shelves.row_metadata.get(&shelf.id);
                        let label = meta.map_or(shelf.id.as_str(), |m| m.title.as_str());
                        let provider = meta.and_then(|m| m.subtitle.clone());
                        let is_favorites = meta.is_some_and(|m| m.kind == ShelfRowKind::Favorites);
                        let is_watch_next = meta.is_some_and(|m| m.kind == ShelfRowKind::WatchNext);
                        let is_watchlist = meta.is_some_and(|m| m.kind == ShelfRowKind::Watchlist);
                        let empty_message = meta.and_then(|m| m.empty_message.clone());
                        let row_focus = match &focus {
                            Focus::Shelf { row, item } if row == &shelf.id => Some(item.as_deref()),
                            _ => None,
                        };
                        let row_active = row_focus.is_some();
                        // Smoothly dissolve shelves as they scroll above the top of
                        // the shelf viewport instead of hard-clipping under the hero.
                        let shelf_opacity = self
                            .shelves
                            .scroll
                            .bounds_for_item(shelf_index)
                            .map(|child| {
                                let visual_top = child.top() + self.shelves.scroll.offset().y
                                    - self.shelves.scroll.bounds().top();
                                if visual_top >= px(0.0) {
                                    1.0
                                } else {
                                    let fade_span = (child.size.height * 0.55).max(px(48.0));
                                    let raw = (1.0 + visual_top.as_f32() / fade_span.as_f32())
                                        .clamp(0.0, 1.0);
                                    raw * raw * (3.0 - 2.0 * raw)
                                }
                            })
                            .unwrap_or(1.0);
                        let (card_width, visible_cards) = Self::shelf_card_window(
                            is_favorites,
                            self.shelves.horizontal_scroll.get(&shelf.id),
                            window,
                        );
                        let cached_cards = self.shelves.cards.entry(shelf.id.clone()).or_default();
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .pt(rems(layout::SHELF_ROW_TOP_PAD_REM))
                            .when(shelf_opacity < 0.995, |row| row.opacity(shelf_opacity))
                            .when(
                                !shelf.items.is_empty() || empty_message.is_some(),
                                |shelf| {
                                    shelf.child(
                                        div()
                                            .px(rems(0.5))
                                            .flex()
                                            .items_center()
                                            .gap(rems(0.5625))
                                            .text_size(rems(0.9375))
                                            .line_height(rems(
                                                layout::SHELF_HEADING_LINE_HEIGHT_REM,
                                            ))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(if row_active {
                                                rgb(0xf4f2ee)
                                            } else {
                                                rgb(0xc6cdd8)
                                            })
                                            .child(label.to_owned())
                                            .when_some(provider, |heading, provider| {
                                                heading.child(
                                                    div()
                                                        .text_size(rems(0.6875))
                                                        .font_weight(gpui::FontWeight::NORMAL)
                                                        .text_color(rgb(0x9ca6b6))
                                                        .child(provider),
                                                )
                                            }),
                                    )
                                },
                            )
                            .child(
                                div()
                                    .id(shelf.id.clone())
                                    .flex()
                                    .gap(rems(layout::SHELF_CARD_GAP_REM))
                                    // Internal vertical & edge padding gives elevated cards
                                    // and soft drop shadows breathing room inside the scroll clip.
                                    .pt(rems(layout::SHELF_CARDS_TOP_PAD_REM))
                                    .pb(rems(layout::SHELF_CARDS_BOTTOM_PAD_REM))
                                    .pl(rems(0.5))
                                    .pr(rems(2.25))
                                    .overflow_x_scroll()
                                    .when_some(
                                        self.shelves.horizontal_scroll.get(&shelf.id),
                                        |row, scroll| row.track_scroll(scroll),
                                    )
                                    .when(shelf.items.is_empty(), |row| {
                                        if is_favorites {
                                            let empty_target = Focus::Shelf {
                                                row: shelf.id.clone(),
                                                item: None,
                                            };
                                            let elevation = focus_elevation(
                                                &self.motion.focus_springs,
                                                &empty_target,
                                            )
                                            .unwrap_or(0.0);
                                            row.child(Self::home_button(
                                                "Choose favorites",
                                                empty_target,
                                                row_focus == Some(None),
                                                card(
                                                    "Choose favorites",
                                                    row_focus == Some(None),
                                                    CardKind::Action,
                                                    None,
                                                    None,
                                                    None,
                                                    elevation,
                                                    live_shadow,
                                                    rem_px,
                                                    scale_factor,
                                                ),
                                                cx,
                                            ))
                                        } else {
                                            let label = empty_message
                                                .as_deref()
                                                .unwrap_or("No items available");
                                            row.child(
                                                div()
                                                    .rounded(rems(0.625))
                                                    .border_1()
                                                    .border_color(rgba(0xffffff14))
                                                    .bg(rgba(0x141a24b8))
                                                    .px(rems(1.1))
                                                    .py(rems(0.85))
                                                    .text_size(rems(0.875))
                                                    .text_color(rgb(0x9ca6b6))
                                                    .child(label.to_owned()),
                                            )
                                        }
                                    })
                                    .children(shelf.items.iter().enumerate().map(
                                        |(index, item)| {
                                            let focused = row_focus == Some(Some(item.as_str()));
                                            let elevation = focus_elevation_for(
                                                &self.motion.focus_springs,
                                                &shelf.id,
                                                item,
                                            );
                                            let animating_card = focused || elevation.is_some();
                                            if !animating_card && !visible_cards.contains(&index) {
                                                // ScrollHandle addresses row children by index.
                                                return div()
                                                    .flex_none()
                                                    .w(rems(card_width))
                                                    .h(rems(layout::card_height_rem(card_width)))
                                                    .into_any_element();
                                            }
                                            let item_target = Focus::Shelf {
                                                row: shelf.id.clone(),
                                                item: Some(item.clone()),
                                            };
                                            let watchlist_item = self
                                                .shelves
                                                .watchlist_index
                                                .get(item.as_str())
                                                .and_then(|&idx| {
                                                    self.preferences.library.watchlist.get(idx)
                                                });
                                            let label = self
                                                .launcher
                                                .app(item)
                                                .map(|app| app.label.as_str())
                                                .or_else(|| {
                                                    self.listings
                                                        .entries
                                                        .get(item)
                                                        .map(|listing| listing.title.as_str())
                                                })
                                                .or_else(|| {
                                                    self.catalog
                                                        .entry(item)
                                                        .map(|entry| entry.title.as_str())
                                                })
                                                .or_else(|| {
                                                    watchlist_item
                                            .map(screenroom_core::library::WatchlistItem::title)
                                                })
                                                .unwrap_or(item);
                                            let app_artwork = self.app_artwork.get(item);
                                            let icon = app_artwork.map(|artwork| {
                                                ImageSource::Image(artwork.image.clone())
                                            });
                                            #[cfg(target_os = "android")]
                                            let icon = self
                                                .android
                                                .media_artwork
                                                .visible_tiles
                                                .get(item)
                                                .cloned()
                                                .map(ImageSource::Render)
                                                .or(icon);
                                            #[cfg(target_os = "linux")]
                                            let icon = crate::find_demo_tile(
                                                &self.backdrop.demo_tiles,
                                                &self.listings.entries,
                                                watchlist_item,
                                                item,
                                            )
                                            .or(icon);
                                            let listing_item = self.listings.entries.get(item);
                                            let progress =
                                                listing_item.and_then(|listing| listing.progress);
                                            let source_badge = if is_watch_next {
                                                listing_item
                                                    .map(|listing| listing.publisher.as_str())
                                            } else if is_watchlist {
                                                watchlist_item.and_then(|wl| {
                                                    match wl {
                                        screenroom_core::library::WatchlistItem::Channel {
                                            publisher,
                                            ..
                                        } => Some(publisher.as_str()),
                                        screenroom_core::library::WatchlistItem::Tmdb {
                                            ..
                                        } => None,
                                    }
                                                })
                                            } else {
                                                None
                                            };
                                            let kind = if is_favorites {
                                                if app_artwork.is_some_and(|artwork| artwork.banner)
                                                {
                                                    CardKind::AppBanner
                                                } else {
                                                    CardKind::App
                                                }
                                            } else {
                                                CardKind::Media
                                            };
                                            #[cfg(target_os = "android")]
                                            let icon = if matches!(kind, CardKind::AppBanner) {
                                                let baked = if animating_card {
                                                    app_artwork.and_then(|artwork| {
                                                        artwork.banner_focused.clone()
                                                    })
                                                } else {
                                                    app_artwork.and_then(|artwork| {
                                                        artwork.banner_unfocused.clone()
                                                    })
                                                };
                                                baked.map(ImageSource::Render).or(icon)
                                            } else {
                                                icon
                                            };
                                            let contents = if animating_card {
                                                if let Some(cached) = cached_cards.get_mut(item) {
                                                    cached.frame = shelf_card_frame;
                                                }
                                                card(
                                                    label,
                                                    focused,
                                                    kind,
                                                    icon,
                                                    progress,
                                                    source_badge,
                                                    elevation.unwrap_or(0.0),
                                                    live_shadow,
                                                    rem_px,
                                                    scale_factor,
                                                )
                                                .into_any_element()
                                            } else {
                                                let new_card = || ShelfCard {
                                                    label: label.to_owned(),
                                                    kind,
                                                    artwork: icon.clone(),
                                                    progress,
                                                };
                                                let cached = cached_cards
                                                    .entry(item.clone())
                                                    .or_insert_with(|| CachedShelfCard {
                                                        content: cx.new(|_| new_card()),
                                                        frame: shelf_card_frame,
                                                    });
                                                let current = cached.content.read(cx);
                                                if current.label != label
                                                    || current.kind != kind
                                                    || current.progress != progress
                                                    || !same_image(&current.artwork, &icon)
                                                {
                                                    // A new view identity updates the cached paint
                                                    // in this frame, including newly loaded artwork.
                                                    cached.content = cx.new(|_| new_card());
                                                }
                                                cached.frame = shelf_card_frame;
                                                cached
                                                    .content
                                                    .clone()
                                                    .cached(
                                                        gpui::StyleRefinement::default()
                                                            .flex_none()
                                                            .w(rems(card_width))
                                                            .h(rems(layout::card_height_rem(
                                                                card_width,
                                                            ))),
                                                    )
                                                    .into_any_element()
                                            };
                                            Self::home_button(
                                                label,
                                                item_target,
                                                focused,
                                                contents,
                                                cx,
                                            )
                                            .into_any_element()
                                        },
                                    )),
                            )
                    }),
            )
            .child(div().flex_none().h(trailing_space))
    }
}
