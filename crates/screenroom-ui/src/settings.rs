use std::collections::BTreeSet;

use gpui::{FontWeight, div, linear_color_stop, linear_gradient, prelude::*, rems, rgb};

pub const WATCH: &str = "Continue Watching";
const DISCOVERY: [&str; 3] = ["Trending Movies", "Recommendations", "Trending TV"];

#[derive(Clone, Debug)]
#[cfg_attr(target_os = "android", derive(serde::Deserialize, serde::Serialize))]
#[cfg_attr(target_os = "android", serde(rename_all = "camelCase", default))]
pub struct Preferences {
    pub compact_ui: bool,
    pub clock24: bool,
    pub glow: bool,
    pub hidden_rows: BTreeSet<String>,
    pub discovery_row_order: Vec<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            compact_ui: false,
            clock24: true,
            glow: true,
            hidden_rows: BTreeSet::new(),
            discovery_row_order: DISCOVERY.map(str::to_owned).to_vec(),
        }
    }
}

impl Preferences {
    pub fn discovery(&self) -> Vec<&'static str> {
        let mut order = Vec::new();
        for row in self
            .discovery_row_order
            .iter()
            .map(String::as_str)
            .chain(DISCOVERY)
        {
            if let Some(&known) = DISCOVERY.iter().find(|name| **name == row)
                && !order.contains(&known)
            {
                order.push(known);
            }
        }
        order
    }

    pub fn reorder(&mut self, row: &str, forward: bool) {
        let mut order = self.discovery();
        if let Some(index) = order.iter().position(|name| *name == row) {
            let neighbor = if forward {
                (index + 1 < order.len()).then_some(index + 1)
            } else {
                index.checked_sub(1)
            };
            if let Some(neighbor) = neighbor {
                order.swap(index, neighbor);
                self.discovery_row_order = order.into_iter().map(str::to_owned).collect();
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Favorites,
    Rows,
    Sources,
    HomeButton,
    Clock,
    Scale,
    Glow,
    Android,
    Credits,
    Row(&'static str),
    Listings,
    Jellyfin,
    Refresh,
    TmdbToken,
    ChooseHome,
    Overlay,
    Accessibility,
}

impl Control {
    fn summary(self, preferences: &Preferences) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Self::Favorites => ("Edit favorites", "Pin, remove, or reorder apps"),
            Self::Rows => ("Home rows", "Choose and reorder your shelves"),
            Self::Sources => ("Sources", "TV channels and Jellyfin"),
            Self::Credits => ("Credits", "Artwork and data providers"),
            Self::HomeButton => ("Home button", "Set up Screenroom for your remote"),
            Self::Clock => (
                "Clock format",
                if preferences.clock24 {
                    "24-hour"
                } else {
                    "12-hour"
                },
            ),
            Self::Scale => (
                "UI scale",
                if preferences.compact_ui {
                    "Compact"
                } else {
                    "Standard"
                },
            ),
            Self::Glow => ("Ambient glow", if preferences.glow { "On" } else { "Off" }),
            Self::Android => ("Android Settings", "Network, accounts, and device settings"),
            _ => return None,
        })
    }

    pub fn label(self, preferences: &Preferences) -> String {
        match self {
            Self::Favorites => "Edit favorites".into(),
            Self::Rows => "Home rows".into(),
            Self::Sources => "Sources".into(),
            Self::HomeButton => "Home button".into(),
            Self::Clock => format!(
                "Clock format · {}",
                if preferences.clock24 {
                    "24-hour"
                } else {
                    "12-hour"
                }
            ),
            Self::Scale => format!(
                "UI scale · {}",
                if preferences.compact_ui {
                    "Compact"
                } else {
                    "Standard"
                }
            ),
            Self::Glow => format!(
                "Ambient glow · {}",
                if preferences.glow { "On" } else { "Off" }
            ),
            Self::Android => "Android Settings".into(),
            Self::Credits => "Credits".into(),
            Self::Row(name) => format!(
                "{name} · {}",
                if preferences.hidden_rows.contains(name) {
                    "Hidden"
                } else {
                    "Visible"
                }
            ),
            Self::Listings => "Allow TV listings".into(),
            Self::Jellyfin => "Jellyfin Quick Connect".into(),
            Self::Refresh => "Refresh media".into(),
            Self::TmdbToken => "TMDB access token".into(),
            Self::ChooseHome => "Choose Android Home".into(),
            Self::Overlay => "Display over other apps".into(),
            Self::Accessibility => "Screenroom accessibility".into(),
        }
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
    Control::Android,
];

pub const SOURCES: &[Control] = &[
    Control::Listings,
    Control::Jellyfin,
    Control::TmdbToken,
    Control::Refresh,
];
pub const HOME_BUTTON: &[Control] = &[
    Control::ChooseHome,
    Control::Overlay,
    Control::Accessibility,
];

pub fn panel_surface() -> gpui::Div {
    div()
        .absolute()
        .inset_0()
        .px(rems(2.25))
        .py(rems(1.25))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(rgb(0x1a2030), 0.0),
            linear_color_stop(rgb(0x0a0d13), 0.75),
        ))
}

pub fn panel_heading(title: &str) -> gpui::Div {
    div()
        .flex_none()
        .text_size(rems(2.0))
        .font_family("Instrument Serif")
        .child(title.to_owned())
}

fn setting(
    control: Control,
    selected: Control,
    preferences: &Preferences,
    cx: &gpui::Context<crate::Home>,
) -> impl gpui::IntoElement {
    let label = control.label(preferences);
    let focused = control == selected;
    let (title, subtitle) = control
        .summary(preferences)
        .map_or((label.as_str(), None), |(title, subtitle)| {
            (title, Some(subtitle))
        });
    let contents = div()
        .relative()
        .flex()
        .items_center()
        .gap_2()
        .px(rems(0.9375))
        .py(rems(0.75))
        .rounded(rems(0.5625))
        .bg(rgb(if focused { 0x262d38 } else { 0x181d26 }))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .gap(rems(0.125))
                .child(
                    div()
                        .text_size(rems(1.0))
                        .line_height(rems(1.25))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.to_owned()),
                )
                .when_some(subtitle, |copy, subtitle| {
                    copy.child(
                        div()
                            .text_size(rems(0.75))
                            .line_height(rems(1.0))
                            .text_color(rgb(0xaeb5c0))
                            .child(subtitle),
                    )
                }),
        )
        .child(
            div()
                .text_size(rems(1.25))
                .text_color(rgb(0xaeb5c0))
                .child("›"),
        )
        .when(focused, |tile| tile.child(crate::focus_ring(0.5625)));
    crate::modal_button(label, focused, contents, cx, move |home, window, cx| {
        if home
            .settings_controls()
            .is_some_and(|(_, controls)| controls.contains(&control))
        {
            home.settings_select = control;
            home.settings_key("enter", window, cx);
        }
    })
}

pub fn element(
    title: &str,
    controls: &[Control],
    selected: Control,
    preferences: &Preferences,
    scroll: &gpui::ScrollHandle,
    cx: &gpui::Context<crate::Home>,
) -> gpui::Stateful<gpui::Div> {
    panel_surface()
        .id("settings-panel")
        .overflow_y_scroll()
        .track_scroll(scroll)
        .flex()
        .flex_col()
        .gap_2()
        .child(panel_heading(title))
        .when(title == "Settings", |panel| {
            panel
                .child(div().mt_2().flex().flex_none().gap_5().children(
                    ["Home", "System and appearance"].map(|heading| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .pl_1()
                            .text_size(rems(1.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xaeb5c0))
                            .child(heading)
                    }),
                ))
                .children(
                    (0..HOME_CONTROLS.len().max(SYSTEM_CONTROLS.len())).map(|row| {
                        div().flex().flex_none().gap_5().children(
                            [HOME_CONTROLS, SYSTEM_CONTROLS].map(|group| {
                                div().flex_1().min_w_0().when_some(
                                    group.get(row),
                                    |column, control| {
                                        column.child(setting(*control, selected, preferences, cx))
                                    },
                                )
                            }),
                        )
                    }),
                )
        })
        .when(title != "Settings", |panel| {
            panel.children(
                controls
                    .iter()
                    .map(|control| setting(*control, selected, preferences, cx)),
            )
        })
        .when(title == "Home rows", |panel| {
            panel.child("Select to show or hide a shelf. Left and Right move discovery shelves.")
        })
        .when(title == "Credits", |panel| {
            panel
                .child("This product uses the TMDB API but is not endorsed or certified by TMDB.")
                .child("Digital availability data from JustWatch.")
                .child("Artwork and titles belong to their respective providers.")
                .child("Manrope and Instrument Serif are bundled under the SIL Open Font License.")
                .child("The Earth backdrop is distributed under the Unsplash License.")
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
                    .copied()
                    .collect(),
            ),
            Route::HomeRows => (
                "Home rows",
                std::iter::once(WATCH)
                    .chain(self.preferences.discovery())
                    .map(Control::Row)
                    .collect(),
            ),
            Route::Sources => ("Sources", SOURCES.to_vec()),
            Route::HomeButton => ("Home button", HOME_BUTTON.to_vec()),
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
        self.navigation.open(route);
        self.settings_select = self
            .settings_controls()
            .and_then(|(_, controls)| controls.first().copied())
            .unwrap_or(Control::Favorites);
        #[cfg(target_os = "android")]
        if inspect_home {
            self.refresh_home_status(cx);
        }
        self.settings_scroll.scroll_to_item(0);
        cx.notify();
    }

    pub fn home_status_lines(&self) -> Vec<String> {
        #[cfg(target_os = "android")]
        {
            let mut lines = Vec::new();
            match &self.home_status {
                Some(status) => {
                    lines.push(format!(
                        "Android Home · {}",
                        status.home.as_deref().unwrap_or("Unavailable")
                    ));
                    lines.push(format!(
                        "Display over other apps · {}",
                        if status.overlay { "Allowed" } else { "Off" }
                    ));
                    lines.push(format!(
                        "Screenroom accessibility · {}",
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
                None => lines.push("Home status · checking".into()),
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
            if key == "escape" {
                self.navigation.back();
                self.settings_select = Control::Credits;
                self.settings_scroll.scroll_to_item(0);
                cx.notify();
            }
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
                    "left" => groups[0][row.min(groups[0].len() - 1)],
                    "right" => groups[1][row.min(groups[1].len() - 1)],
                    "up" => groups[column][row.saturating_sub(1)],
                    _ => groups[column][(row + 1).min(groups[column].len() - 1)],
                };
                self.settings_select = destination;
            }
            "up" => self.settings_select = controls[index.saturating_sub(1)],
            "down" => self.settings_select = controls[(index + 1).min(controls.len() - 1)],
            "left" | "right" => {
                if let Control::Row(row) = self.settings_select {
                    self.preferences.reorder(row, key == "right");
                    self.apply_settings(cx);
                }
            }
            "escape" => {
                let previous = match self.navigation.route() {
                    Route::HomeRows => Control::Rows,
                    Route::Sources => Control::Sources,
                    Route::HomeButton => Control::HomeButton,
                    Route::Credits => Control::Credits,
                    _ => Control::Favorites,
                };
                self.navigation.back();
                self.settings_select = previous;
            }
            "enter" => match self.settings_select {
                Control::Favorites => self.open_drawer(Route::EditFavorites, window, cx),
                Control::Rows => self.open_settings(Route::HomeRows, cx),
                Control::Sources => self.open_settings(Route::Sources, cx),
                Control::HomeButton => self.open_settings(Route::HomeButton, cx),
                Control::Credits => self.open_settings(Route::Credits, cx),
                Control::Clock => {
                    self.preferences.clock24 = !self.preferences.clock24;
                    self.apply_settings(cx);
                }
                Control::Scale => {
                    self.preferences.compact_ui = !self.preferences.compact_ui;
                    self.apply_settings(cx);
                }
                Control::Glow => {
                    self.preferences.glow = !self.preferences.glow;
                    self.apply_settings(cx);
                }
                Control::Row(row) => {
                    if !self.preferences.hidden_rows.remove(row) {
                        self.preferences.hidden_rows.insert(row.to_owned());
                    }
                    self.apply_settings(cx);
                }
                #[cfg(target_os = "android")]
                Control::Android => crate::android::open_settings(),
                #[cfg(target_os = "android")]
                Control::Listings => crate::android::request_listings_permission(),
                #[cfg(target_os = "android")]
                Control::Jellyfin => {
                    self.navigation.open(Route::Jellyfin);
                    self.jellyfin.update(cx, |panel, cx| panel.enter(cx));
                }
                #[cfg(target_os = "android")]
                Control::TmdbToken => self.open_tmdb_token(window, cx),
                #[cfg(target_os = "android")]
                Control::Refresh => {
                    self.refresh_listings(window, cx);
                    self.catalog.invalidate();
                    self.refresh_catalog(window, cx);
                    self.jellyfin
                        .update(cx, |panel, cx| panel.force_refresh(window, cx));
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
            } else {
                index + 1
            };
            self.settings_scroll.scroll_to_item(scroll_index);
        }
        cx.notify();
    }

    fn apply_settings(&mut self, cx: &mut gpui::Context<Self>) {
        #[cfg(target_os = "android")]
        crate::android::save_settings(&self.preferences);
        self.sync_shelves();
        cx.notify();
    }
}
