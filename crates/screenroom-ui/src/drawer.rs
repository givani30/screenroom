use std::time::Instant;

use gpui::{
    BoxShadow, Context, Focusable, Hsla, KeyDownEvent, ObjectFit, ScrollHandle, Window, div, img,
    prelude::*, px, rems, rgb, rgba,
};
use gpui_kit::component::input::Input;
use screenroom_core::{
    color::AmbientPalette,
    navigation::{Direction, Route},
};

use crate::{AppArtwork, Home, layout, settings, shelves::focus_ring};

#[derive(Default)]
pub(crate) struct DrawerState {
    pub(crate) selection: Option<String>,
    pub(crate) press: Option<(Instant, String)>,
    pub(crate) scroll: ScrollHandle,
}

pub(crate) fn drawer_neighbor(
    index: Option<usize>,
    direction: Direction,
    columns: usize,
    count: usize,
) -> Option<usize> {
    match (index, direction) {
        (None, Direction::Down) if count > 0 => Some(0),
        (None, _) => None,
        (Some(index), Direction::Up) => index.checked_sub(columns),
        (Some(index), Direction::Down) => {
            let next_row = (index / columns + 1) * columns;
            Some(if next_row < count {
                (index + columns).min(count - 1)
            } else {
                index
            })
        }
        (Some(index), Direction::Left) => Some(if index % columns == 0 {
            index
        } else {
            index - 1
        }),
        (Some(index), Direction::Right) => {
            Some(if (index + 1) % columns == 0 || index + 1 == count {
                index
            } else {
                index + 1
            })
        }
    }
}

#[cfg(test)]
#[test]
fn drawer_focus_respects_row_edges_and_the_search_field() {
    assert_eq!(drawer_neighbor(None, Direction::Down, 3, 5), Some(0));
    assert_eq!(drawer_neighbor(None, Direction::Down, 3, 0), None);
    assert_eq!(drawer_neighbor(Some(2), Direction::Right, 3, 5), Some(2));
    assert_eq!(drawer_neighbor(Some(2), Direction::Down, 3, 5), Some(4));
    assert_eq!(drawer_neighbor(Some(4), Direction::Down, 3, 5), Some(4));
    assert_eq!(drawer_neighbor(Some(1), Direction::Up, 3, 5), None);
}

fn drawer_tile(
    label: &str,
    focused: bool,
    artwork: Option<&AppArtwork>,
    editing: bool,
    pinned: bool,
    accent_rgb: [f32; 3],
) -> impl IntoElement {
    let banner = artwork.filter(|image| image.banner && !editing);
    let icon = artwork.filter(|image| !image.banner);
    let accent = AmbientPalette::to_rgb_u32(accent_rgb);
    let shadow: Hsla = rgba(0x00000072).into();

    let face = div()
        .relative()
        .overflow_hidden()
        .flex()
        .items_center()
        .gap_3()
        .px(rems(0.95))
        .when(editing, |tile| tile.h(rems(3.0)))
        .when(!editing, |tile| tile.w_full().aspect_ratio(16.0 / 9.0))
        .rounded(rems(0.625))
        .border_1()
        .border_color(rgba(if focused { 0xeef3fbdd } else { 0xffffff12 }))
        .bg(if focused {
            rgba(0x222b3ae8)
        } else {
            rgba(0x141a24c8)
        })
        .text_size(rems(0.875))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(if focused { 0xf8f6f2 } else { 0xe4e9f2 }))
        .when_some(icon, |tile, icon| {
            tile.child(img(icon.image.clone()).size(rems(2.0)).flex_none())
        })
        .when_some(banner, |tile, banner| {
            tile.child(
                img(banner.image.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(rems(0.625))
                    .object_fit(ObjectFit::Contain),
            )
        })
        .when(banner.is_none(), |tile| {
            tile.child(div().flex_1().min_w_0().truncate().child(label.to_owned()))
        })
        .when(editing, |tile| {
            tile.child(
                div()
                    .flex()
                    .items_center()
                    .gap(rems(0.35))
                    .px(rems(0.6))
                    .py(rems(0.2))
                    .rounded_full()
                    .border_1()
                    .border_color(rgba(if pinned { 0xffffff28 } else { 0xffffff14 }))
                    .bg(if pinned {
                        rgba(0xffffff1a)
                    } else {
                        rgba(0x0b0f16aa)
                    })
                    .when(pinned, |pill| {
                        pill.child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(rgb(accent)))
                    })
                    .child(
                        div()
                            .text_size(rems(0.75))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(if pinned { 0xf4f2ee } else { 0x9aa5b6 }))
                            .child(if pinned { "Pinned" } else { "Available" }),
                    ),
            )
        })
        .when(!editing && pinned && focused, |tile| {
            tile.child(
                div()
                    .absolute()
                    .top(rems(0.4))
                    .left(rems(0.45))
                    .flex()
                    .items_center()
                    .gap(rems(0.28))
                    .px(rems(0.45))
                    .py(rems(0.14))
                    .rounded_full()
                    .bg(rgba(0x0a0d13c4))
                    .child(div().w(px(5.0)).h(px(5.0)).rounded_full().bg(rgb(accent)))
                    .child(
                        div()
                            .text_size(rems(0.625))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(0xeef3fb))
                            .child("Pinned"),
                    ),
            )
        })
        .when(focused, |tile| tile.child(focus_ring(0.625, 1.0)));

    if focused {
        div()
            .relative()
            .rounded(rems(0.625))
            .mt(px(-2.0))
            .mb(px(2.0))
            .shadow(vec![
                BoxShadow::new(px(0.0), px(6.0), shadow).blur_radius(px(10.0)),
            ])
            .child(face)
    } else {
        face
    }
}

impl Home {
    pub(crate) fn drawer_open(&self) -> bool {
        matches!(
            self.navigation.route(),
            Route::AppDrawer | Route::EditFavorites
        )
    }

    pub(crate) fn open_drawer(
        &mut self,
        route: Route,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drawer.press = None;
        self.drawer.scroll.scroll_to_item(0);
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.drawer.selection = self
            .launcher
            .matching_apps("")
            .next()
            .map(|app| app.id.clone());
        self.navigation.open(route);
        self.route_transition = Some(Instant::now());
        cx.notify();
    }

    pub(crate) fn drawer_columns(&self, window: &Window) -> usize {
        if self.navigation.route() == &Route::EditFavorites {
            return 1;
        }
        layout::drawer_columns(
            window.viewport_size().width.as_f32(),
            window.rem_size().as_f32(),
        )
    }

    pub(crate) fn move_drawer_focus(
        &mut self,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query = self.search.read(cx).value();
        let apps: Vec<_> = self.launcher.matching_apps(&query).collect();
        let index = self
            .drawer
            .selection
            .as_deref()
            .and_then(|id| apps.iter().position(|app| app.id == id));
        let columns = self.drawer_columns(window);
        let next = drawer_neighbor(index, direction, columns, apps.len());
        self.drawer.selection = next.map(|index| apps[index].id.clone());
        if let Some(index) = next {
            self.keyboard_focus.focus(window, cx);
            self.drawer.scroll.scroll_to_item(index / columns);
        } else {
            self.search.read(cx).focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn activate_drawer_selection(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.drawer.selection.clone() else {
            return;
        };
        let query = self.search.read(cx).value();
        if !self.launcher.matches(&query, &id) {
            return;
        }
        if self.navigation.route() == &Route::EditFavorites {
            self.open_app_actions(id, cx);
        } else {
            #[cfg(target_os = "android")]
            crate::android::launch_app(&id);
            #[cfg(target_os = "linux")]
            log::info!("Launch fixture app {id}");
        }
    }

    pub(crate) fn toggle_all_apps(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_long_press();
        self.suppress_enter_until_up = false;
        self.select_press = None;
        self.drawer.press = None;
        self.overlay = crate::modals::OverlayState::None;
        if self.navigation.route() == &Route::AppDrawer {
            self.navigation.home();
            self.keyboard_focus.focus(window, cx);
            self.scroll_to_focus();
            self.maybe_match_focused_media(window, cx);
            cx.notify();
            return;
        }
        self.catalog.close();
        self.reset_home_rows_transients();
        self.navigation.home();
        self.open_drawer(Route::AppDrawer, window, cx);
    }

    pub(crate) fn drawer_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        match key {
            "up" | "down" | "left" | "right" => {
                if matches!(key, "left" | "right")
                    && self.search.read(cx).focus_handle(cx).is_focused(window)
                {
                    return false;
                }
                self.cancel_long_press();
                self.drawer.press = None;
                let direction = match key {
                    "up" => Direction::Up,
                    "down" => Direction::Down,
                    "left" => Direction::Left,
                    _ => Direction::Right,
                };
                self.move_drawer_focus(direction, window, cx);
            }
            "enter" => {
                if self.search.read(cx).focus_handle(cx).is_focused(window) {
                    return false;
                }
                if !event.is_held
                    && self.drawer.press.is_none()
                    && let Some(id) = self.drawer.selection.clone()
                {
                    self.drawer.press = Some((Instant::now(), id.clone()));
                    self.schedule_long_press(window, cx, move |home, _window, cx| {
                        if home
                            .drawer
                            .press
                            .take()
                            .is_some_and(|(_, pressed)| pressed == id)
                            && home.drawer_open()
                            && home.drawer.selection.as_ref() == Some(&id)
                            && home.launcher.matches(&home.search.read(cx).value(), &id)
                        {
                            home.suppress_enter_until_up = true;
                            home.open_app_actions(id, cx);
                        }
                    });
                }
            }
            "escape" => {
                self.cancel_long_press();
                self.drawer.press = None;
                if self.search.read(cx).focus_handle(cx).is_focused(window) {
                    self.move_drawer_focus(Direction::Down, window, cx);
                    self.keyboard_focus.focus(window, cx);
                } else {
                    self.navigation.back();
                    self.keyboard_focus.focus(window, cx);
                    if self.navigation.route() == &Route::Home {
                        self.maybe_match_focused_media(window, cx);
                    }
                }
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    pub(crate) fn render_drawer(
        &self,
        live_accent: [f32; 3],
        live_glow: [f32; 3],
        route_entrance: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let viewport = window.viewport_size();
        let editing = self.navigation.route() == &Route::EditFavorites;
        let query = self.search.read(cx).value();
        let query = query.trim();
        let matches: Vec<_> = self.launcher.matching_apps(query).collect();
        let columns = self.drawer_columns(window);
        let count_label = if editing {
            format!("{} pinned", self.launcher.visible_favorites().count())
        } else {
            format!("{} installed", matches.len())
        };
        let accent = AmbientPalette::to_rgb_u32(live_accent);
        settings::panel_surface(live_glow, self.preferences.glow, route_entrance)
            .flex()
            .flex_col()
            .gap(rems(1.0))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .pb(rems(0.75))
                    .border_b_1()
                    .border_color(rgba(0xffffff12))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(rems(0.85))
                            .child(settings::panel_heading(if editing {
                                "Edit favorites"
                            } else {
                                "All apps"
                            }))
                            .child(
                                div()
                                    .text_size(rems(0.75))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(accent))
                                    .child(count_label.to_uppercase()),
                            ),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .w(rems(20.0))
                            .child(Input::new(&self.search)),
                    ),
            )
            .child(
                div()
                    .id("drawer-results")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(rems(layout::DRAWER_COLUMN_GAP_REM))
                    .pt(rems(0.4))
                    .pb(rems(1.5))
                    .px(rems(0.35))
                    .overflow_y_scroll()
                    .track_scroll(&self.drawer.scroll)
                    .when(matches.is_empty(), |list| {
                        list.child(
                            div()
                                .py(rems(2.0))
                                .text_size(rems(0.9375))
                                .text_color(rgb(0x98a3b4))
                                .child("No matching apps"),
                        )
                    })
                    .children(matches.chunks(columns).map(|row| {
                        div()
                            .flex()
                            .flex_none()
                            .gap(rems(layout::DRAWER_COLUMN_GAP_REM))
                            .children(row.iter().map(|app| {
                                let focused = self.drawer.selection.as_deref() == Some(&app.id);
                                let artwork = self.app_artwork.get(&app.id);
                                let pinned = self.launcher.is_pinned(&app.id);
                                let id = app.id.clone();
                                div()
                                    .id(app.id.clone())
                                    .role(gpui::Role::Button)
                                    .aria_label(app.label.clone())
                                    .when(focused, |tile| tile.aria_active_descendant())
                                    .on_click(cx.listener(move |home, _, window, cx| {
                                        if home.drawer_open() {
                                            home.drawer.selection = Some(id.clone());
                                            home.keyboard_focus.focus(window, cx);
                                            home.activate_drawer_selection(cx);
                                            cx.notify();
                                        }
                                    }))
                                    .relative()
                                    .flex_1()
                                    .min_w_0()
                                    .when(!editing, |tile| {
                                        tile.max_w(px(layout::drawer_tile_max_width_px(
                                            viewport.width.as_f32(),
                                            window.rem_size().as_f32(),
                                            columns,
                                        )))
                                    })
                                    .when(editing, |tile| tile.max_w(rems(36.0)))
                                    .child(drawer_tile(
                                        &app.label,
                                        focused,
                                        artwork,
                                        editing,
                                        pinned,
                                        live_accent,
                                    ))
                            }))
                    })),
            )
    }
}
