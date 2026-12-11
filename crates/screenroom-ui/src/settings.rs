use std::time::{Duration, Instant};

use gpui::{
    AnyElement, BoxShadow, Context, FontWeight, Hsla, ImageSource, Window, div, img,
    linear_color_stop, linear_gradient, point, prelude::*, px, rems, rgb, rgba,
};
use screenroom_core::{
    color::AmbientPalette,
    motion::{MotionTokens, Spring1D},
    navigation::Route,
    settings::{
        SettingsBackAction, SettingsFocusZone, SettingsModal, SettingsSection, SettingsState,
        SettingsSubView, SettingsTarget, TmdbEditorField,
    },
};

use crate::{
    Home,
    modals::modal_button,
    shelves::focus_ring,
    ten_foot::{
        app_artwork_badge, badge_color_for_id, cycler_pill, editorial_heading, hairline_row,
        section_eyebrow, section_heading, status_pill, tactile_switch,
    },
};

/// Builds a scrollable pane's children while recording which child index each
/// focus target maps to. Generic over both the element type and the target key
/// so non-settings panes (e.g. onboarding) can use their own target enum
/// instead of borrowing [`SettingsTarget`] variants.
pub(crate) struct PaneBuilder<E = gpui::AnyElement, K = SettingsTarget> {
    children: Vec<E>,
    targets: Vec<(K, usize)>,
}

impl<E, K> PaneBuilder<E, K> {
    pub(crate) fn new() -> Self {
        Self {
            children: Vec::new(),
            targets: Vec::new(),
        }
    }

    pub(crate) fn push(&mut self, child: E) {
        self.children.push(child);
    }

    pub(crate) fn push_target(&mut self, target: K, child: E) {
        let index = self.children.len();
        self.children.push(child);
        self.targets.push((target, index));
    }

    /// Pushes one child that multiple focus targets map to (e.g. an action bar
    /// containing several buttons).
    pub(crate) fn push_targets(&mut self, targets: impl IntoIterator<Item = K>, child: E) {
        let index = self.children.len();
        self.children.push(child);
        self.targets
            .extend(targets.into_iter().map(|target| (target, index)));
    }

    pub(crate) fn finish(self) -> (Vec<E>, Vec<(K, usize)>) {
        (self.children, self.targets)
    }
}

pub(crate) struct SettingsMotion {
    pub rail_y: Spring1D,
    pub pane_enter: Spring1D,
}

impl Default for SettingsMotion {
    fn default() -> Self {
        Self {
            rail_y: Spring1D::new(
                0.0,
                MotionTokens::FOCUS_STIFFNESS,
                MotionTokens::FOCUS_DAMPING,
                0.2,
            ),
            pane_enter: Spring1D::focus(1.0),
        }
    }
}

impl SettingsMotion {
    pub fn trigger_pane_enter(&mut self, now: Instant, reduce_motion: bool) {
        if reduce_motion {
            self.pane_enter.snap(1.0);
        } else {
            self.pane_enter.snap(0.0);
            self.pane_enter.retarget(1.0, now);
        }
    }

    pub fn retarget_rail(
        &mut self,
        section: SettingsSection,
        pitch_px: f32,
        now: Instant,
        reduce_motion: bool,
    ) {
        let target = section.index() as f32 * pitch_px;
        if reduce_motion {
            self.rail_y.snap(target);
        } else {
            self.rail_y.retarget(target, now);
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

/// Layered dark-glass surface used by All Apps Drawer and Search.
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
        .font_family(crate::theme::SERIF_FONT)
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

#[cfg(target_os = "linux")]
fn linux_cache_dirs() -> Vec<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".cache"))
        });
    base.map(|root| {
        vec![
            root.join("screenroom").join("artwork"),
            root.join("screenroom").join("tmdb"),
        ]
    })
    .unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn dir_size_bytes(path: &std::path::Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total += dir_size_bytes(&p);
        } else if let Ok(meta) = entry.metadata() {
            total += meta.len();
        }
    }
    total
}

impl Home {
    pub(crate) fn settings_open(&self) -> bool {
        self.navigation.route() == &Route::Settings
    }

    #[cfg(target_os = "android")]
    pub(crate) fn refresh_home_status(&mut self, cx: &mut Context<Self>) {
        if self.android.home_status_task.is_some() {
            return;
        }
        let request = cx
            .background_executor()
            .spawn(async { crate::android::home_status() });
        self.android.home_status_task = Some(cx.spawn(async move |home, cx| {
            let status = request.await;
            let _ = home.update(cx, |home, cx| {
                home.android.home_status = status;
                home.android.home_status_task = None;
                cx.notify();
            });
        }));
    }

    pub(crate) fn trigger_settings_pane_enter(&mut self, cx: &Context<Self>) {
        let reduce = self.preferences.reduce_motion || cx.reduce_motion();
        self.settings_ui
            .motion
            .trigger_pane_enter(Instant::now(), reduce);
    }

    pub(crate) fn settings_scroll_reset(&mut self) {
        self.motion.scroll_springs.remove("settings-right");
        self.settings_ui.scroll.set_offset(point(px(0.0), px(0.0)));
    }

    pub(crate) fn show_settings_toast(
        &mut self,
        message: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        self.settings_ui.toast = Some(message.into());
        self.settings_ui.toast_task = Some(cx.spawn(async move |home, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = home.update(cx, |home, cx| {
                home.settings_ui.toast = None;
                home.settings_ui.toast_task = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(crate) fn refresh_media_cache_size(&mut self, cx: &mut Context<Self>) {
        if self.settings_ui.cache_size_task.is_some() {
            return;
        }
        let measure = cx.background_executor().spawn(async move {
            #[cfg(target_os = "android")]
            {
                crate::android::media_cache_size()
            }
            #[cfg(target_os = "linux")]
            {
                linux_cache_dirs()
                    .iter()
                    .map(|dir| dir_size_bytes(dir))
                    .sum()
            }
            #[cfg(not(any(target_os = "android", target_os = "linux")))]
            {
                0u64
            }
        });
        self.settings_ui.cache_size_task = Some(cx.spawn(async move |home, cx| {
            let bytes = measure.await;
            let _ = home.update(cx, |home, cx| {
                home.preferences.media_cache_bytes = bytes;
                home.settings_ui.cache_size_task = None;
                cx.notify();
            });
        }));
    }

    pub(crate) fn clear_media_cache_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_ui.clear_cache_task.is_some() {
            return;
        }
        let clear = cx.background_executor().spawn(async move {
            #[cfg(target_os = "android")]
            {
                crate::android::clear_media_cache()
            }
            #[cfg(target_os = "linux")]
            {
                for dir in linux_cache_dirs() {
                    if dir.exists() {
                        let _ = std::fs::remove_dir_all(&dir);
                    }
                }
                true
            }
            #[cfg(not(any(target_os = "android", target_os = "linux")))]
            {
                true
            }
        });
        self.settings_ui.clear_cache_task = Some(cx.spawn_in(window, async move |home, cx| {
            let cleared = clear.await;
            let _ = cx.update(|window, cx| {
                let _ = home.update(cx, |home, cx| {
                    home.settings_ui.clear_cache_task = None;
                    if cleared {
                        #[cfg(target_os = "android")]
                        {
                            crate::artwork::reset_disk_cache_usage();
                            crate::catalog::reset_match_cache();
                            home.catalog.invalidate_rows();
                        }
                        home.preferences.media_cache_bytes = 0;
                        home.finish_settings_change(window, cx);
                        home.show_settings_toast("Cleared artwork & TMDB cache", cx);
                    }
                });
            });
        }));
    }

    pub(crate) fn ensure_wallpaper_previews(&mut self, cx: &mut Context<Self>) {
        if !self.backdrop.wallpaper_previews.is_empty()
            || self.backdrop.wallpaper_previews_task.is_some()
        {
            return;
        }
        let load = cx.background_executor().spawn(async move {
            crate::wallpapers::PRESETS
                .iter()
                .filter_map(|preset| {
                    let bytes = crate::wallpapers::load_bytes(preset)?;
                    Some((preset.id, preset.format, bytes))
                })
                .collect::<Vec<(&'static str, gpui::ImageFormat, Vec<u8>)>>()
        });
        self.backdrop.wallpaper_previews_task = Some(cx.spawn(async move |home, cx| {
            let loaded = load.await;
            let _ = home.update(cx, |home, cx| {
                home.backdrop.wallpaper_previews = loaded
                    .into_iter()
                    .map(|(id, format, bytes)| {
                        (
                            id,
                            ImageSource::Image(std::sync::Arc::new(gpui::Image::from_bytes(
                                format, bytes,
                            ))),
                        )
                    })
                    .collect();
                home.backdrop.wallpaper_previews_task = None;
                cx.notify();
            });
        }));
    }

    fn on_enter_settings_section(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        match section {
            SettingsSection::Appearance => self.ensure_wallpaper_previews(cx),
            SettingsSection::System => {
                #[cfg(target_os = "android")]
                self.refresh_home_status(cx);
                self.refresh_media_cache_size(cx);
            }
            _ => {}
        }
    }

    pub(crate) fn open_settings(
        &mut self,
        section: SettingsSection,
        enter_right: bool,
        cx: &mut Context<Self>,
    ) {
        if self.navigation.route() != &Route::Settings {
            self.navigation.open(Route::Settings);
        }
        self.motion.route_transition = Some(Instant::now());
        self.settings = SettingsState::default();

        let wp_id = crate::wallpapers::set(&self.preferences.wallpaper).0;
        self.settings.wallpaper_index = crate::wallpapers::SETS
            .iter()
            .position(|(id, _)| *id == wp_id)
            .unwrap_or(0);
        self.settings.focused_app_id = self
            .launcher
            .visible_favorites()
            .next()
            .or_else(|| self.launcher.apps().first())
            .map(|app| app.id.clone());

        self.settings.select_section(section, enter_right);
        self.settings_scroll_reset();

        let reduce = self.preferences.reduce_motion || cx.reduce_motion();
        self.settings_ui.motion.rail_y.snap(
            section.index() as f32 * crate::theme::rail_item_pitch(self.preferences.compact_ui),
        );
        self.settings_ui
            .motion
            .trigger_pane_enter(Instant::now(), reduce);

        self.on_enter_settings_section(section, cx);
        cx.notify();
    }

    fn sync_settings_right_scroll(&mut self) {
        let Some((_, child_idx)) = self
            .settings_ui
            .right_targets
            .iter()
            .find(|(target, _)| *target == self.settings.focus_target)
        else {
            return;
        };
        let handle = self.settings_ui.scroll.clone();
        let bounds = handle.bounds();
        let offset = handle.offset();
        let margin = px(36.0);
        let to = handle.bounds_for_item(*child_idx).map(|child| {
            let y = crate::layout::focus_axis_offset(
                bounds.top(),
                bounds.bottom(),
                child.top(),
                child.bottom(),
                child.size.height,
                offset.y,
                margin,
            );
            let max_y = handle.max_offset().y.max(px(0.0));
            point(px(0.0), y.clamp(-max_y, px(0.0)))
        });
        match to {
            Some(to) => self.retarget_scroll("settings-right", handle, to),
            None => handle.scroll_to_item(*child_idx),
        }
    }

    fn retarget_settings_rail(&mut self, cx: &Context<Self>) {
        let reduce = self.preferences.reduce_motion || cx.reduce_motion();
        let pitch_px = crate::theme::rail_item_pitch(self.preferences.compact_ui);
        self.settings_ui.motion.retarget_rail(
            self.settings.section,
            pitch_px,
            Instant::now(),
            reduce,
        );
    }

    fn switch_settings_section(
        &mut self,
        section: SettingsSection,
        enter_right: bool,
        cx: &mut Context<Self>,
    ) {
        if self.settings.select_section(section, enter_right) {
            self.settings_scroll_reset();
            self.trigger_settings_pane_enter(cx);
        }
        self.retarget_settings_rail(cx);
        self.on_enter_settings_section(section, cx);
        if enter_right {
            self.sync_settings_right_scroll();
        }
        cx.notify();
    }

    pub(crate) fn settings_key_down(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 1. Active Modal
        if let Some(modal) = self.settings.modal.clone() {
            if self.handle_home_rows_modal_key(key, window, cx) {
                cx.notify();
                return;
            }
            if let SettingsModal::PinnedAppOptions {
                app_id, selected, ..
            } = modal
            {
                let idx = selected.min(1);
                match key {
                    "up" => {
                        if let Some(SettingsModal::PinnedAppOptions { selected, .. }) =
                            self.settings.modal.as_mut()
                        {
                            *selected = idx.saturating_sub(1);
                        }
                    }
                    "down" => {
                        if let Some(SettingsModal::PinnedAppOptions { selected, .. }) =
                            self.settings.modal.as_mut()
                        {
                            *selected = (idx + 1).min(1);
                        }
                    }
                    "escape" => self.settings.close_modal(),
                    "enter" => {
                        if idx == 0 {
                            self.enter_favorites_move_mode(&app_id, cx);
                        } else {
                            self.toggle_pin_app_action(&app_id, window, cx);
                            self.settings.close_modal();
                        }
                    }
                    _ => return,
                }
                cx.notify();
            }
            return;
        }

        // 2. Explicit Home Rows Reorder Mode
        if self.settings.row_reorder.is_some() {
            match key {
                "up" => {
                    if self
                        .settings
                        .shift_reordering_row(&mut self.preferences.rows, -1)
                    {
                        self.apply_preferences(window, cx);
                        self.sync_settings_right_scroll();
                    }
                }
                "down" => {
                    if self
                        .settings
                        .shift_reordering_row(&mut self.preferences.rows, 1)
                    {
                        self.apply_preferences(window, cx);
                        self.sync_settings_right_scroll();
                    }
                }
                "enter" => {
                    if let Some(row_id) = self.settings.commit_row_reorder() {
                        let title = self
                            .preferences
                            .rows
                            .iter()
                            .find(|r| r.id == row_id)
                            .map(|r| r.title.clone())
                            .unwrap_or_else(|| "row".into());
                        self.apply_preferences(window, cx);
                        self.show_settings_toast(format!("Saved position for \"{title}\""), cx);
                    }
                }
                "escape" => {
                    self.settings_back_step(window, cx);
                }
                _ => return,
            }
            cx.notify();
            return;
        }

        // 3. Explicit Favorites Move Mode
        if self.settings.fav_move.is_some() {
            match key {
                "left" | "right" => {
                    let forward = key == "right";
                    let app_id = self
                        .settings
                        .fav_move
                        .as_ref()
                        .map(|m| m.app_id.clone())
                        .unwrap_or_default();
                    let mut order = self.launcher.favorite_order();
                    if self.launcher.shift_favorite(&mut order, &app_id, forward) {
                        self.launcher.restore_favorites(order.ids().to_vec());
                        self.sync_pinned_strip_to_app(&app_id);
                        self.sync_shelves();
                    }
                }
                "enter" => {
                    if let Some(app_id) = self.settings.commit_fav_move() {
                        #[cfg(target_os = "android")]
                        crate::android::save_favorites(self.launcher.favorite_ids());
                        self.sync_shelves();
                        let name = self
                            .launcher
                            .app(&app_id)
                            .map(|a| a.label.clone())
                            .unwrap_or_else(|| "app".into());
                        self.show_settings_toast(format!("Saved position for {name}"), cx);
                    }
                }
                "escape" => {
                    self.settings_back_step(window, cx);
                }
                _ => return,
            }
            cx.notify();
            return;
        }

        // 4. Left Rail Navigation
        if self.settings.focus_zone == SettingsFocusZone::Rail {
            match key {
                "up" => {
                    if self.settings.move_rail(-1) {
                        self.settings_scroll_reset();
                        self.trigger_settings_pane_enter(cx);
                        self.retarget_settings_rail(cx);
                        self.on_enter_settings_section(self.settings.section, cx);
                    }
                }
                "down" => {
                    if self.settings.move_rail(1) {
                        self.settings_scroll_reset();
                        self.trigger_settings_pane_enter(cx);
                        self.retarget_settings_rail(cx);
                        self.on_enter_settings_section(self.settings.section, cx);
                    }
                }
                "right" | "enter" => {
                    self.settings.enter_right_pane();
                    self.sync_settings_right_scroll();
                }
                "escape" => {
                    self.navigation.back();
                    self.motion.route_transition = Some(Instant::now());
                    if self.navigation.route() == &Route::Home {
                        self.maybe_match_focused_media(window, cx);
                    }
                }
                _ => return,
            }
            cx.notify();
            return;
        }

        // 5. Right Pane Navigation
        match key {
            "escape" => {
                self.settings_back_step(window, cx);
            }
            "left" | "right" => {
                let forward = key == "right";
                let delta = if forward { 1 } else { -1 };
                match self.settings.focus_target.clone() {
                    SettingsTarget::WallpaperStrip => {
                        if let Some(index) = self.settings.move_strip(
                            self.settings.wallpaper_index,
                            crate::wallpapers::SETS.len(),
                            forward,
                        ) {
                            self.settings.wallpaper_index = index;
                            let (id, name) = crate::wallpapers::SETS[index];
                            self.preferences.wallpaper = id.to_owned();
                            self.apply_preferences(window, cx);
                            self.show_settings_toast(format!("Wallpaper: {name}"), cx);
                        }
                    }
                    SettingsTarget::PinnedStrip => {
                        if let Some(index) = self.settings.move_strip(
                            self.settings.pinned_strip_index,
                            self.launcher.visible_favorites().count(),
                            forward,
                        ) {
                            self.settings.pinned_strip_index = index;
                            self.settings_ui.pinned_scroll.scroll_to_item(index);
                            if let Some(app) = self.launcher.visible_favorites().nth(index) {
                                self.settings.focused_app_id = Some(app.id.clone());
                            }
                        }
                    }
                    SettingsTarget::TmdbField(field)
                        if matches!(
                            field,
                            TmdbEditorField::Preset
                                | TmdbEditorField::MediaType
                                | TmdbEditorField::SortOrder
                                | TmdbEditorField::YearMin
                                | TmdbEditorField::YearMax
                                | TmdbEditorField::MinRating
                                | TmdbEditorField::MinVotes
                                | TmdbEditorField::Region
                                | TmdbEditorField::Limit
                        ) =>
                    {
                        self.cycle_tmdb_editor_field(field, forward, cx);
                    }
                    SettingsTarget::GraphicsBackend => {
                        self.preferences.graphics_backend =
                            self.preferences.graphics_backend.cycle(delta);
                        self.apply_preferences(window, cx);
                        self.show_settings_toast(
                            format!("Backend: {}", self.preferences.graphics_backend.label()),
                            cx,
                        );
                    }
                    SettingsTarget::MediaCacheLimit => {
                        self.change_media_cache_limit(delta, window, cx);
                    }
                    _ if !forward && self.settings.sub_view.is_none() => {
                        self.settings.return_to_rail();
                    }
                    _ => return,
                }
            }
            "up" | "down" => {
                if self.settings.section == SettingsSection::Credits
                    && self.settings.sub_view.is_none()
                {
                    let mut offset = self.settings_ui.scroll.offset();
                    if key == "up" {
                        offset.y = (offset.y + px(64.0)).min(px(0.0));
                    } else {
                        offset.y =
                            (offset.y - px(64.0)).max(-self.settings_ui.scroll.max_offset().y);
                    }
                    self.settings_ui.scroll.set_offset(offset);
                } else {
                    let targets: Vec<SettingsTarget> = self
                        .settings_ui
                        .right_targets
                        .iter()
                        .map(|(t, _)| t.clone())
                        .collect();
                    let delta = if key == "down" { 1 } else { -1 };
                    self.settings.move_vertical(&targets, delta);
                    if let SettingsTarget::InstalledApp(id) = &self.settings.focus_target {
                        self.settings.focused_app_id = Some(id.clone());
                    }
                    self.sync_settings_right_scroll();
                }
            }
            "enter" => {
                self.settings_activate(window, cx);
                return;
            }
            _ => return,
        }
        cx.notify();
    }

    /// Runs one Back/Esc unwind step over the settings surface: active modal →
    /// reorder/move session → drill-in sub-view → rail. Right-pane rows never
    /// leave the section on Esc; that hand-off happens through `Back`.
    fn settings_back_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.settings.back_step(&mut self.preferences.rows) {
            Some(SettingsBackAction::RowReorderReverted) => {
                self.apply_preferences(window, cx);
                self.sync_settings_right_scroll();
                self.show_settings_toast("Row order reverted", cx);
            }
            Some(SettingsBackAction::FavoritesMoveReverted { app_id, snapshot }) => {
                self.launcher.restore_favorites(snapshot);
                self.sync_pinned_strip_to_app(&app_id);
                self.sync_shelves();
                self.show_settings_toast("Favorites order reverted", cx);
            }
            Some(SettingsBackAction::SubViewClosed) => {
                self.settings_scroll_reset();
                self.trigger_settings_pane_enter(cx);
                self.sync_settings_right_scroll();
            }
            _ => {}
        }
        cx.notify();
    }

    pub(crate) fn settings_activate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.sub_view.is_some() || self.settings.section == SettingsSection::HomeRows {
            let target = self.settings.focus_target.clone();
            self.home_rows_activate_target(&target, window, cx);
            cx.notify();
            return;
        }

        match self.settings.focus_target.clone() {
            SettingsTarget::WallpaperStrip => {
                let (id, name) = crate::wallpapers::SETS[self.settings.wallpaper_index];
                self.preferences.wallpaper = id.to_owned();
                self.apply_preferences(window, cx);
                self.show_settings_toast(format!("Wallpaper: {name}"), cx);
            }
            SettingsTarget::AmbientGlow => {
                self.preferences.glow = !self.preferences.glow;
                self.apply_preferences(window, cx);
                self.show_settings_toast(
                    format!(
                        "Ambient Glow: {}",
                        if self.preferences.glow { "On" } else { "Off" }
                    ),
                    cx,
                );
            }
            SettingsTarget::CompactUi => {
                self.preferences.compact_ui = !self.preferences.compact_ui;
                self.apply_preferences(window, cx);
                self.show_settings_toast(
                    format!(
                        "UI Scale: {}",
                        if self.preferences.compact_ui {
                            "Compact"
                        } else {
                            "Standard"
                        }
                    ),
                    cx,
                );
            }
            SettingsTarget::Clock24 => {
                self.preferences.clock24 = !self.preferences.clock24;
                self.apply_preferences(window, cx);
                self.show_settings_toast(
                    format!(
                        "Clock: {}",
                        if self.preferences.clock24 {
                            "24-hour"
                        } else {
                            "12-hour"
                        }
                    ),
                    cx,
                );
            }
            SettingsTarget::ReduceMotion => {
                self.preferences.reduce_motion = !self.preferences.reduce_motion;
                self.apply_preferences(window, cx);
                self.show_settings_toast(
                    format!(
                        "Reduce Motion: {}",
                        if self.preferences.reduce_motion {
                            "On"
                        } else {
                            "Off"
                        }
                    ),
                    cx,
                );
            }
            SettingsTarget::PinnedStrip => {
                if self.settings.fav_move.is_some() {
                    if let Some(app_id) = self.settings.commit_fav_move() {
                        #[cfg(target_os = "android")]
                        crate::android::save_favorites(self.launcher.favorite_ids());
                        self.sync_shelves();
                        let name = self
                            .launcher
                            .app(&app_id)
                            .map(|a| a.label.clone())
                            .unwrap_or_else(|| "app".into());
                        self.show_settings_toast(format!("Saved position for {name}"), cx);
                    }
                } else if let Some(app) = self
                    .launcher
                    .visible_favorites()
                    .nth(self.settings.pinned_strip_index)
                {
                    let app_id = app.id.clone();
                    self.settings.focused_app_id = Some(app_id.clone());
                    self.settings.modal = Some(SettingsModal::PinnedAppOptions {
                        app_id,
                        selected: 0,
                        return_target: SettingsTarget::PinnedStrip,
                    });
                }
            }
            SettingsTarget::InstalledApp(app_id) => {
                self.settings.focused_app_id = Some(app_id.clone());
                self.toggle_pin_app_action(&app_id, window, cx);
            }
            SettingsTarget::RefreshCatalog | SettingsTarget::SyncNow => {
                #[cfg(target_os = "android")]
                {
                    self.refresh_listings(window, cx);
                    self.catalog.invalidate_rows();
                    self.ensure_nearby_tmdb_rows(true, window, cx);
                }
                self.show_settings_toast("Listings & catalog refreshed", cx);
            }
            SettingsTarget::ListingsPermission => {
                #[cfg(target_os = "android")]
                crate::android::request_listings_permission();
                #[cfg(not(target_os = "android"))]
                self.show_settings_toast("TV listings permission is managed on Android TV", cx);
            }
            SettingsTarget::DefaultHome => {
                #[cfg(target_os = "android")]
                crate::android::open_home_setting(
                    crate::preferences::HomeSettingAction::ChooseHome,
                );
                #[cfg(not(target_os = "android"))]
                self.show_settings_toast("Default Home chooser opens on Android TV", cx);
            }
            SettingsTarget::OverlayPermission => {
                #[cfg(target_os = "android")]
                crate::android::open_home_setting(crate::preferences::HomeSettingAction::Overlay);
                #[cfg(not(target_os = "android"))]
                self.show_settings_toast("Overlay settings open on Android TV", cx);
            }
            SettingsTarget::AccessibilityOverride => {
                #[cfg(target_os = "android")]
                crate::android::open_home_setting(
                    crate::preferences::HomeSettingAction::Accessibility,
                );
                #[cfg(not(target_os = "android"))]
                self.show_settings_toast("Accessibility settings open on Android TV", cx);
            }
            SettingsTarget::AndroidSettings => {
                #[cfg(target_os = "android")]
                crate::android::open_settings();
                #[cfg(not(target_os = "android"))]
                self.show_settings_toast("Android TV system settings open on device", cx);
            }
            SettingsTarget::BackupExport => self.begin_backup_export(cx),
            SettingsTarget::BackupImport => self.begin_backup_import(cx),
            SettingsTarget::GraphicsBackend => {
                self.preferences.graphics_backend = self.preferences.graphics_backend.cycle(1);
                self.apply_preferences(window, cx);
                self.show_settings_toast(
                    format!("Backend: {}", self.preferences.graphics_backend.label()),
                    cx,
                );
            }
            SettingsTarget::ClearCache => {
                self.clear_media_cache_action(window, cx);
            }
            SettingsTarget::MediaCacheLimit => {
                self.change_media_cache_limit(1, window, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Settings > Home & System: "Media Cache Limit" cycler. Persists the new
    /// bound immediately and enforces it on disk right away (an effective
    /// shrink trims the oldest artwork), so the setting is never just
    /// cosmetic. Displayed hero/tiles stay protected during the sweep.
    fn change_media_cache_limit(
        &mut self,
        delta: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preferences.media_cache_max_bytes =
            screenroom_core::cache_policy::step_media_cache_limit(
                self.preferences.media_cache_max_bytes,
                delta,
            );
        let max_bytes = self.preferences.media_cache_max_bytes;
        // Enforce the new bound on disk right away (an effective shrink
        // trims the oldest artwork). Linux demo builds maintain no artwork
        // cache; the Settings clear entry handles those directories.
        #[cfg(target_os = "android")]
        {
            let directory = crate::android::artwork_cache_dir();
            let sweep = cx.background_executor().spawn(async move {
                crate::artwork::enforce_artwork_cache(
                    directory,
                    max_bytes,
                    screenroom_core::cache_policy::max_files_for_bytes(max_bytes),
                )
            });
            // The sweep changed the on-disk cache size; refresh the usage
            // display once it lands, or Settings > System keeps showing the
            // pre-shrink total until the section is re-entered.
            cx.spawn(async move |home, cx| {
                sweep.await;
                let _ = home.update(cx, |home, cx| home.refresh_media_cache_size(cx));
            })
            .detach();
        }
        self.apply_preferences(window, cx);
        self.show_settings_toast(format!("Cache limit: {}", format_bytes(max_bytes)), cx);
    }

    fn sync_pinned_strip_to_app(&mut self, app_id: &str) {
        if let Some(pos) = self
            .launcher
            .visible_favorites()
            .position(|app| app.id == app_id)
        {
            self.settings.pinned_strip_index = pos;
        } else {
            let count = self.launcher.visible_favorites().count();
            self.settings.pinned_strip_index = self
                .settings
                .pinned_strip_index
                .min(count.saturating_sub(1));
        }
        self.settings_ui
            .pinned_scroll
            .scroll_to_item(self.settings.pinned_strip_index);
        self.settings.focused_app_id = Some(app_id.to_owned());
    }

    pub(crate) fn enter_favorites_move_mode(&mut self, app_id: &str, cx: &mut Context<Self>) {
        self.settings
            .enter_fav_move(app_id.to_owned(), self.launcher.favorite_ids());
        self.sync_pinned_strip_to_app(app_id);
        self.show_settings_toast(
            "Move Mode: ← → to reorder · Enter to save · Esc to cancel",
            cx,
        );
    }

    fn toggle_pin_app_action(
        &mut self,
        app_id: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now_pinned = !self.launcher.is_pinned(app_id);
        self.launcher.set_pinned(app_id, now_pinned);
        #[cfg(target_os = "android")]
        crate::android::save_favorites(self.launcher.favorite_ids());
        self.sync_shelves();
        let count = self.launcher.visible_favorites().count();
        if self.settings.pinned_strip_index >= count {
            self.settings.pinned_strip_index = count.saturating_sub(1);
        }
        let name = self
            .launcher
            .app(app_id)
            .map(|a| a.label.clone())
            .unwrap_or_else(|| "App".into());
        self.show_settings_toast(
            format!(
                "{name}: {}",
                if now_pinned {
                    "Pinned to Home"
                } else {
                    "Unpinned"
                }
            ),
            cx,
        );
    }

    pub(crate) fn render_settings(
        &mut self,
        live_accent: [f32; 3],
        live_glow: [f32; 3],
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let accent = AmbientPalette::to_rgb_u32(live_accent);
        let wash_alpha = if self.preferences.glow { 0.48 } else { 0.10 };
        let wash_top = rgba(AmbientPalette::to_rgba_u32(live_glow, wash_alpha));
        let pane_t = self
            .settings_ui
            .motion
            .pane_enter
            .position()
            .clamp(0.0, 1.0);
        let rail_y_px = self.settings_ui.motion.rail_y.position();
        let rail_focused =
            self.settings.focus_zone == SettingsFocusZone::Rail && self.settings.modal.is_none();
        let wp_set = crate::wallpapers::set(&self.preferences.wallpaper);
        let wp_preset =
            crate::wallpapers::image_for_set(wp_set.0, crate::wallpapers::current_rotation());

        let (right_children, right_targets) =
            self.render_settings_right_children(live_accent, wp_preset, cx);
        self.settings_ui.right_targets = right_targets;
        let shadow: Hsla = rgba(0x00000080).into();

        div()
            .absolute()
            .inset_0()
            .bg(rgb(0x0a0d13))
            .flex()
            .flex_col()
            .child(div().absolute().inset_0().bg(linear_gradient(
                135.0,
                linear_color_stop(rgb(0x0a0d13), 0.25),
                linear_color_stop(wash_top, 1.0),
            )))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    // LEFT RAIL (27%)
                    .child(
                        div()
                            .w(gpui::relative(0.27))
                            .h_full()
                            .flex_none()
                            .px(rems(1.75))
                            .py(rems(2.25))
                            .bg(rgba(0x0a0d1399))
                            .border_r_1()
                            .border_color(rgba(0xffffff12))
                            .flex()
                            .flex_col()
                            .gap(rems(2.0))
                            .child(
                                div()
                                    .px(rems(0.65))
                                    .flex()
                                    .items_center()
                                    .gap(rems(0.85))
                                    .child(
                                        img(self.backdrop.screenroom_logo.clone())
                                            .flex_none()
                                            .w(px(36.0))
                                            .h(px(36.0))
                                            .rounded(rems(0.55))
                                            .object_fit(gpui::ObjectFit::Cover),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(section_eyebrow("SCREENROOM", live_accent))
                                            .child(
                                                div()
                                                    .text_size(rems(1.875))
                                                    .line_height(rems(1.95))
                                                    .font_family(crate::theme::SERIF_FONT)
                                                    .text_color(rgb(0xf6f4f0))
                                                    .child("Settings"),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .relative()
                                    .flex()
                                    .flex_col()
                                    .gap(rems(0.35))
                                    .child(
                                        div()
                                            .absolute()
                                            .top(px(rail_y_px))
                                            .left_0()
                                            .right_0()
                                            .h(rems(2.85))
                                            .rounded(rems(0.75))
                                            .bg(if rail_focused {
                                                rgba(0x202938ff)
                                            } else {
                                                rgba(0xffffff11)
                                            })
                                            .when(rail_focused, |ind| {
                                                ind.shadow(vec![
                                                    BoxShadow::new(px(0.0), px(8.0), shadow)
                                                        .blur_radius(px(16.0)),
                                                ])
                                                .child(focus_ring(0.75, 1.0))
                                            })
                                            .when(!rail_focused, |ind| {
                                                ind.border_l_2().border_color(rgb(accent))
                                            }),
                                    )
                                    .children(SettingsSection::ALL.into_iter().map(|sec| {
                                        let active = self.settings.section == sec;
                                        let item = div()
                                            .relative()
                                            .h(rems(2.85))
                                            .px(rems(1.0))
                                            .rounded(rems(0.75))
                                            .flex()
                                            .items_center()
                                            .child(
                                                div()
                                                    .text_size(rems(1.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(if active {
                                                        0xf6f4f0
                                                    } else {
                                                        0x9aa7ba
                                                    }))
                                                    .child(sec.label()),
                                            );
                                        modal_button(
                                            format!("sr-rail:{sec:?}"),
                                            rail_focused && active,
                                            item,
                                            cx,
                                            move |home, _, cx| {
                                                home.switch_settings_section(sec, false, cx);
                                            },
                                        )
                                    })),
                            ),
                    )
                    // RIGHT EDITORIAL STAGE (73%)
                    .child(
                        div()
                            .relative()
                            .w(gpui::relative(0.73))
                            .h_full()
                            .min_w_0()
                            .when(
                                self.settings.section == SettingsSection::Appearance
                                    && self.settings.sub_view.is_none(),
                                |stage| {
                                    stage.child(self.render_contextual_upper_right_art(
                                        live_accent,
                                        wp_preset,
                                        window,
                                    ))
                                },
                            )
                            .child(
                                div()
                                    .id("settings-right-pane")
                                    .relative()
                                    .size_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.settings_ui.scroll)
                                    .px(rems(3.25))
                                    .pt(rems(2.25 + 0.45 * (1.0 - pane_t)))
                                    .pb(rems(3.0))
                                    .opacity(0.16 + 0.84 * pane_t)
                                    .flex()
                                    .flex_col()
                                    .gap(rems(if self.preferences.compact_ui {
                                        0.45
                                    } else {
                                        0.6
                                    }))
                                    .children(right_children),
                            ),
                    ),
            )
            .when_some(self.settings_ui.toast.as_deref(), |root, message| {
                root.child(
                    div()
                        .absolute()
                        .bottom(rems(1.5))
                        .right(rems(2.0))
                        .px(rems(0.9))
                        .py(rems(0.35))
                        .rounded_full()
                        .bg(rgba(0x141a24ee))
                        .border_1()
                        .border_color(rgba(0xffffff22))
                        .text_size(rems(0.8125))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0xf6f4f0))
                        .child(message.to_owned()),
                )
            })
            .when_some(
                self.render_settings_modal(live_accent, cx),
                |root, modal| root.child(modal),
            )
    }

    fn render_contextual_upper_right_art(
        &self,
        _live_accent: [f32; 3],
        wp_preset: &'static crate::wallpapers::WallpaperPreset,
        _window: &Window,
    ) -> gpui::Div {
        // Only rendered for the Appearance section (see the call site).
        debug_assert_eq!(self.settings.section, SettingsSection::Appearance);
        let art = if let Some(src) = self.backdrop.wallpaper_previews.get(wp_preset.id) {
            img(src.clone())
                .size_full()
                .object_fit(gpui::ObjectFit::Cover)
                .opacity(0.48)
                .into_any_element()
        } else {
            div().into_any_element()
        };

        div()
            .absolute()
            .top_0()
            .right_0()
            .w(gpui::relative(0.56))
            .h(gpui::relative(0.42))
            .overflow_hidden()
            .child(art)
            .when(self.settings.section == SettingsSection::Appearance, |el| {
                el.child(div().absolute().inset_0().bg(linear_gradient(
                    90.0,
                    linear_color_stop(rgb(0x0a0d13), 0.0),
                    linear_color_stop(rgba(0x0a0d131f), 1.0),
                )))
                .child(div().absolute().inset_0().bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgba(0x0a0d131f), 0.0),
                    linear_color_stop(rgb(0x0a0d13), 1.0),
                )))
            })
    }

    fn render_settings_right_children(
        &self,
        live_accent: [f32; 3],
        wp_preset: &'static crate::wallpapers::WallpaperPreset,
        cx: &Context<Self>,
    ) -> (Vec<AnyElement>, Vec<(SettingsTarget, usize)>) {
        if let Some(sub_view) = &self.settings.sub_view {
            return match sub_view {
                SettingsSubView::ProviderChannels { package_name, .. } => {
                    self.render_provider_channels_right_pane(package_name, live_accent, cx)
                }
                SettingsSubView::TmdbEditor { .. } => {
                    self.render_tmdb_editor_right_pane(live_accent, cx)
                }
            };
        }

        match self.settings.section {
            SettingsSection::Appearance => {
                self.render_appearance_right_pane(live_accent, wp_preset, cx)
            }
            SettingsSection::HomeRows => self.render_home_rows_right_pane(live_accent, cx),
            SettingsSection::Favorites => self.render_favorites_right_pane(live_accent, cx),
            SettingsSection::Sources => self.render_sources_right_pane(live_accent, cx),
            SettingsSection::System => self.render_system_right_pane(live_accent, cx),
            SettingsSection::Credits => self.render_credits_right_pane(live_accent),
        }
    }

    fn render_appearance_right_pane(
        &self,
        accent_rgb: [f32; 3],
        wp_preset: &'static crate::wallpapers::WallpaperPreset,
        cx: &Context<Self>,
    ) -> (Vec<AnyElement>, Vec<(SettingsTarget, usize)>) {
        let right_focused =
            self.settings.focus_zone == SettingsFocusZone::Right && self.settings.modal.is_none();
        let wp_set = crate::wallpapers::set(&self.preferences.wallpaper);
        let wp_count = crate::wallpapers::PRESETS
            .iter()
            .filter(|img| img.set == wp_set.1)
            .count();
        let wp_desc = if wp_count <= 1 {
            "1 wallpaper".to_owned()
        } else {
            format!("{wp_count} wallpapers · rotates every 5 min")
        };

        let mut pane = PaneBuilder::new();

        // Header
        pane.push(
            div()
                .flex_none()
                .pb(rems(0.5))
                .flex()
                .flex_col()
                .gap(rems(0.2))
                .child(section_eyebrow("APPEARANCE", accent_rgb))
                .child(editorial_heading("Atmosphere & Display"))
                .into_any_element(),
        );

        // Child 1: Wallpaper Set 6-tile horizontal strip
        let wp_focused =
            right_focused && self.settings.focus_target == SettingsTarget::WallpaperStrip;
        let wp_card = hairline_row(wp_focused, false, accent_rgb)
            .flex_col()
            .items_stretch()
            .gap(rems(0.75))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(rems(1.0625))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xf6f4f0))
                                    .child("Wallpaper Set"),
                            )
                            .child(
                                div()
                                    .text_size(rems(0.875))
                                    .text_color(rgb(0x9aa7ba))
                                    .child(format!(
                                        "{} · {} · {wp_desc}",
                                        wp_set.1, wp_preset.name
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .text_size(rems(0.8125))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(if wp_focused { 0xf6f4f0 } else { 0x8f9aad }))
                            .child("← / → Select"),
                    ),
            )
            .child(
                div().flex().gap(rems(0.6)).children(
                    crate::wallpapers::SETS
                        .iter()
                        .enumerate()
                        .map(|(idx, (id, name))| {
                            let active = wp_set.0 == *id;
                            let focused_tile = wp_focused && self.settings.wallpaper_index == idx;
                            let thumb = crate::wallpapers::image_for_set(id, 0);
                            let id_str = *id;
                            let name_str = *name;
                            let tile = div()
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .h(px(62.0))
                                .rounded(rems(0.5))
                                .overflow_hidden()
                                .border_1()
                                .border_color(rgba(if focused_tile {
                                    0xf6f9ffff
                                } else if active {
                                    0xffffffb2
                                } else {
                                    0xffffff26
                                }))
                                .when_some(
                                    self.backdrop.wallpaper_previews.get(thumb.id),
                                    |t, src| {
                                        t.child(
                                            img(src.clone())
                                                .size_full()
                                                .object_fit(gpui::ObjectFit::Cover),
                                        )
                                    },
                                )
                                .child(div().absolute().inset_0().bg(linear_gradient(
                                    180.0,
                                    linear_color_stop(rgba(0x0a0d1300), 0.35),
                                    linear_color_stop(rgba(0x0a0d13e6), 1.0),
                                )))
                                .child(
                                    div()
                                        .absolute()
                                        .bottom(px(5.0))
                                        .left(px(7.0))
                                        .right(px(7.0))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(rems(0.72))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(0xf6f4f0))
                                                .child(name_str),
                                        )
                                        .when(active, |row| {
                                            row.child(
                                                div().w(px(7.0)).h(px(7.0)).rounded_full().bg(rgb(
                                                    AmbientPalette::to_rgb_u32(
                                                        thumb.palette.accent,
                                                    ),
                                                )),
                                            )
                                        }),
                                )
                                .when(focused_tile, |t| t.child(focus_ring(0.5, 1.0)));

                            modal_button(
                                format!("sr-wp:{id_str}"),
                                focused_tile,
                                tile,
                                cx,
                                move |home, window, cx| {
                                    home.settings.wallpaper_index = idx;
                                    home.settings.focus_zone = SettingsFocusZone::Right;
                                    home.settings.focus_target = SettingsTarget::WallpaperStrip;
                                    home.settings.remember_focus(SettingsTarget::WallpaperStrip);
                                    home.preferences.wallpaper = id_str.to_owned();
                                    home.apply_preferences(window, cx);
                                    home.show_settings_toast(format!("Wallpaper: {name_str}"), cx);
                                },
                            )
                            .flex_1()
                        }),
                ),
            );

        pane.push_target(
            SettingsTarget::WallpaperStrip,
            modal_button(
                "sr-pref:wallpaper",
                wp_focused,
                wp_card,
                cx,
                |home, window, cx| {
                    home.settings.focus_zone = SettingsFocusZone::Right;
                    home.settings.focus_target = SettingsTarget::WallpaperStrip;
                    home.settings.remember_focus(SettingsTarget::WallpaperStrip);
                    home.settings_activate(window, cx);
                },
            )
            .into_any_element(),
        );

        // Children 2..5: Switches
        let switches = [
            (
                SettingsTarget::AmbientGlow,
                "Ambient Glow",
                self.preferences.glow,
            ),
            (
                SettingsTarget::CompactUi,
                "Compact UI",
                self.preferences.compact_ui,
            ),
            (
                SettingsTarget::Clock24,
                "24-Hour Clock",
                self.preferences.clock24,
            ),
            (
                SettingsTarget::ReduceMotion,
                "Reduce Motion",
                self.preferences.reduce_motion,
            ),
        ];

        for (target, title, on) in switches {
            let focused = right_focused && self.settings.focus_target == target;
            let t_clone = target.clone();
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(rems(0.1))
                        .child(
                            div()
                                .text_size(rems(1.0625))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf6f4f0))
                                .child(title),
                        ),
                )
                .child(tactile_switch(on, accent_rgb));
            pane.push_target(
                target,
                modal_button(
                    format!("sr-app:{t_clone:?}"),
                    focused,
                    row,
                    cx,
                    move |home, window, cx| {
                        home.settings.focus_zone = SettingsFocusZone::Right;
                        home.settings.focus_target = t_clone.clone();
                        home.settings.remember_focus(t_clone.clone());
                        home.settings_activate(window, cx);
                    },
                )
                .into_any_element(),
            );
        }

        pane.finish()
    }

    fn render_favorites_right_pane(
        &self,
        accent_rgb: [f32; 3],
        cx: &Context<Self>,
    ) -> (Vec<AnyElement>, Vec<(SettingsTarget, usize)>) {
        let right_focused =
            self.settings.focus_zone == SettingsFocusZone::Right && self.settings.modal.is_none();
        let pinned: Vec<_> = self.launcher.visible_favorites().collect();
        let moving_id = self
            .settings
            .fav_move
            .as_ref()
            .map(|mode| mode.app_id.as_str());
        let strip_focused =
            right_focused && self.settings.focus_target == SettingsTarget::PinnedStrip;
        let accent = AmbientPalette::to_rgb_u32(accent_rgb);

        let mut pane = PaneBuilder::new();

        // Header
        pane.push(
            div()
                .flex_none()
                .pb(rems(0.5))
                .flex()
                .flex_col()
                .gap(rems(0.2))
                .child(section_eyebrow("HOME APPS", accent_rgb))
                .child(editorial_heading("Favorites"))
                .into_any_element(),
        );

        // Child 1: Pinned on Home horizontal strip
        let strip_card = hairline_row(strip_focused, moving_id.is_some(), accent_rgb)
            .flex_col()
            .items_stretch()
            .gap(rems(0.75))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(rems(1.0625))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xf6f4f0))
                                    .child(format!("Pinned on Home ({})", pinned.len())),
                            )
                            .when(moving_id.is_some(), |col| {
                                col.child(
                                    div()
                                        .text_size(rems(0.875))
                                        .text_color(rgb(0x9aa7ba))
                                        .child("← / → Shift position · Enter Save · Esc Cancel"),
                                )
                            }),
                    )
                    .when(moving_id.is_some(), |hdr| {
                        hdr.child(
                            div()
                                .px(rems(0.75))
                                .py(rems(0.25))
                                .rounded_full()
                                .bg(rgb(accent))
                                .text_size(rems(0.8125))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0x0a0d13))
                                .child("← → Moving"),
                        )
                    }),
            )
            .child(if pinned.is_empty() {
                div()
                    .py(rems(0.5))
                    .text_size(rems(0.875))
                    .text_color(rgb(0x9aa7ba))
                    .child("No pinned apps. Select any app below to pin it.")
                    .into_any_element()
            } else {
                div()
                    .id("settings-pinned-strip")
                    .w_full()
                    .overflow_x_scroll()
                    .track_scroll(&self.settings_ui.pinned_scroll)
                    .flex()
                    .flex_row()
                    .gap(rems(0.75))
                    .children(pinned.iter().enumerate().map(|(i, app)| {
                        let is_selected = strip_focused && i == self.settings.pinned_strip_index;
                        let is_moving = moving_id == Some(app.id.as_str());
                        let app_id = app.id.clone();
                        let has_banner =
                            self.app_artwork.get(&app.id).is_some_and(|art| art.banner);
                        let card = div()
                            .relative()
                            .w(px(112.0))
                            .h(px(63.0))
                            .rounded(rems(0.5))
                            .overflow_hidden()
                            .bg(rgb(badge_color_for_id(&app.id)))
                            .border_1()
                            .border_color(rgba(if is_moving {
                                0xffffffff
                            } else if is_selected {
                                0xf6f9ffff
                            } else {
                                0xffffff26
                            }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when_some(self.app_artwork.get(&app.id), |tile, art| {
                                // Banner art fills the 16:9 tile; square app
                                // icons letterbox to a centered fit so they
                                // are not stretched across the tile.
                                let fit = if art.banner {
                                    gpui::ObjectFit::Cover
                                } else {
                                    gpui::ObjectFit::Contain
                                };
                                tile.child(
                                    img(ImageSource::Image(art.image.clone()))
                                        .absolute()
                                        .inset_0()
                                        .size_full()
                                        .object_fit(fit),
                                )
                            })
                            .when(!has_banner, |tile| {
                                // Same bottom readability scrim the media
                                // cards use, with the label anchored on it.
                                tile.child(div().absolute().inset_0().bg(linear_gradient(
                                    180.0,
                                    linear_color_stop(rgba(0x0a0d1300), 0.42),
                                    linear_color_stop(rgba(0x0a0d13d8), 1.0),
                                )))
                                .child(
                                    div()
                                        .absolute()
                                        .bottom(rems(0.25))
                                        .w_full()
                                        .px(rems(0.3))
                                        .text_size(rems(0.8125))
                                        .line_height(rems(1.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0xffffff))
                                        .truncate()
                                        .text_center()
                                        .child(app.label.clone()),
                                )
                            })
                            .when(is_selected || is_moving, |tile| {
                                tile.child(focus_ring(0.5, 1.0))
                            });

                        modal_button(
                            format!("sr-pin-tile:{}", app.id),
                            is_selected,
                            card,
                            cx,
                            move |home, window, cx| {
                                home.settings.pinned_strip_index = i;
                                home.settings.focused_app_id = Some(app_id.clone());
                                home.settings.focus_zone = SettingsFocusZone::Right;
                                home.settings.focus_target = SettingsTarget::PinnedStrip;
                                home.settings.remember_focus(SettingsTarget::PinnedStrip);
                                home.settings_activate(window, cx);
                            },
                        )
                        .flex_none()
                    }))
                    .into_any_element()
            });

        pane.push_target(
            SettingsTarget::PinnedStrip,
            modal_button(
                "sr-fav:strip",
                strip_focused,
                strip_card,
                cx,
                |home, window, cx| {
                    home.settings.focus_zone = SettingsFocusZone::Right;
                    home.settings.focus_target = SettingsTarget::PinnedStrip;
                    home.settings.remember_focus(SettingsTarget::PinnedStrip);
                    home.settings_activate(window, cx);
                },
            )
            .into_any_element(),
        );

        // INSTALLED APPS heading
        pane.push(
            div()
                .flex_none()
                .pt(rems(0.85))
                .pb(rems(0.25))
                .px(rems(0.25))
                .child(section_heading("INSTALLED APPS"))
                .into_any_element(),
        );

        // Children 3..N: Installed Apps
        for app in self.launcher.apps() {
            let target = SettingsTarget::InstalledApp(app.id.clone());
            let focused = right_focused && self.settings.focus_target == target;
            let pinned = self.launcher.is_pinned(&app.id);
            let app_id = app.id.clone();

            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .items_center()
                        .gap(rems(0.85))
                        .child(app_artwork_badge(
                            self.app_artwork.get(&app.id),
                            &app.label,
                            &app.id,
                            accent_rgb,
                        ))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .text_size(rems(1.0625))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf6f4f0))
                                .child(app.label.clone()),
                        ),
                )
                .child(status_pill(
                    if pinned { "Pinned" } else { "Available" },
                    pinned,
                    accent_rgb,
                ));

            pane.push_target(
                target,
                modal_button(
                    format!("sr-app-row:{}", app.id),
                    focused,
                    row,
                    cx,
                    move |home, window, cx| {
                        let t = SettingsTarget::InstalledApp(app_id.clone());
                        home.settings.focus_zone = SettingsFocusZone::Right;
                        home.settings.focus_target = t.clone();
                        home.settings.remember_focus(t);
                        home.settings_activate(window, cx);
                    },
                )
                .into_any_element(),
            );
        }

        pane.finish()
    }

    fn render_sources_right_pane(
        &self,
        accent_rgb: [f32; 3],
        cx: &Context<Self>,
    ) -> (Vec<AnyElement>, Vec<(SettingsTarget, usize)>) {
        let right_focused =
            self.settings.focus_zone == SettingsFocusZone::Right && self.settings.modal.is_none();
        let tmdb_count = self
            .preferences
            .rows
            .iter()
            .filter(|r| r.enabled && matches!(r.source, screenroom_core::rows::RowSource::Tmdb(_)))
            .count();
        #[cfg(target_os = "android")]
        let listings_denied = self.listings.permission_denied;
        #[cfg(not(target_os = "android"))]
        let listings_denied = false;
        let provider_count = self.provider_groups().len();

        let mut pane = PaneBuilder::new();

        // Header
        pane.push(
            div()
                .flex_none()
                .pb(rems(0.5))
                .flex()
                .flex_col()
                .gap(rems(0.2))
                .child(section_eyebrow("MEDIA SOURCES", accent_rgb))
                .child(editorial_heading("Sources"))
                .into_any_element(),
        );

        // TMDB heading
        pane.push(
            div()
                .flex_none()
                .pt(rems(0.4))
                .pb(rems(0.25))
                .px(rems(0.25))
                .child(section_heading("TMDB DISCOVERY CATALOG"))
                .into_any_element(),
        );

        // 2: Refresh Catalog
        {
            let focused =
                right_focused && self.settings.focus_target == SettingsTarget::RefreshCatalog;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(rems(0.1))
                        .child(
                            div()
                                .text_size(rems(1.0625))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf6f4f0))
                                .child("Refresh Catalog"),
                        )
                        .child(
                            div()
                                .text_size(rems(0.875))
                                .text_color(rgb(0x9aa7ba))
                                .child(format!(
                                    "Connected · {tmdb_count} active TMDB shelves cached"
                                )),
                        ),
                )
                .child(status_pill("Refresh", true, accent_rgb));
            pane.push_target(
                SettingsTarget::RefreshCatalog,
                modal_button("sr-src:refresh", focused, row, cx, |home, window, cx| {
                    home.settings.focus_zone = SettingsFocusZone::Right;
                    home.settings.focus_target = SettingsTarget::RefreshCatalog;
                    home.settings.remember_focus(SettingsTarget::RefreshCatalog);
                    home.settings_activate(window, cx);
                })
                .into_any_element(),
            );
        }

        // ANDROID TV LISTINGS heading
        pane.push(
            div()
                .flex_none()
                .pt(rems(0.85))
                .pb(rems(0.25))
                .px(rems(0.25))
                .child(section_heading("ANDROID TV LISTINGS"))
                .into_any_element(),
        );

        // 4: Permission row
        {
            let focused =
                right_focused && self.settings.focus_target == SettingsTarget::ListingsPermission;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(rems(0.1))
                        .child(
                            div()
                                .text_size(rems(1.0625))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf6f4f0))
                                .child("Android TV Listings Permission"),
                        )
                        .child(
                            div()
                                .text_size(rems(0.875))
                                .text_color(rgb(0x9aa7ba))
                                .child(if listings_denied {
                                    "Denied · External app providers are hidden in Home Rows".into()
                                } else {
                                    format!("Allowed · {provider_count} providers active")
                                }),
                        ),
                )
                .child(tactile_switch(!listings_denied, accent_rgb));
            pane.push_target(
                SettingsTarget::ListingsPermission,
                modal_button("sr-src:listings", focused, row, cx, |home, window, cx| {
                    home.settings.focus_zone = SettingsFocusZone::Right;
                    home.settings.focus_target = SettingsTarget::ListingsPermission;
                    home.settings
                        .remember_focus(SettingsTarget::ListingsPermission);
                    home.settings_activate(window, cx);
                })
                .into_any_element(),
            );
        }

        // 5: Sync Now
        {
            let focused = right_focused && self.settings.focus_target == SettingsTarget::SyncNow;
            #[cfg(target_os = "android")]
            let sync_sub = self.catalog.refresh_message;
            #[cfg(not(target_os = "android"))]
            let sync_sub: Option<&str> = None;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(rems(0.1))
                        .child(
                            div()
                                .text_size(rems(1.0625))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf6f4f0))
                                .child("Sync Now"),
                        )
                        .when_some(sync_sub, |col, msg| {
                            col.child(
                                div()
                                    .text_size(rems(0.875))
                                    .text_color(rgb(0x9aa7ba))
                                    .child(msg),
                            )
                        }),
                )
                .child(status_pill("Sync", false, accent_rgb));
            pane.push_target(
                SettingsTarget::SyncNow,
                modal_button("sr-src:sync", focused, row, cx, |home, window, cx| {
                    home.settings.focus_zone = SettingsFocusZone::Right;
                    home.settings.focus_target = SettingsTarget::SyncNow;
                    home.settings.remember_focus(SettingsTarget::SyncNow);
                    home.settings_activate(window, cx);
                })
                .into_any_element(),
            );
        }

        pane.finish()
    }

    fn render_system_right_pane(
        &self,
        accent_rgb: [f32; 3],
        cx: &Context<Self>,
    ) -> (Vec<AnyElement>, Vec<(SettingsTarget, usize)>) {
        let right_focused =
            self.settings.focus_zone == SettingsFocusZone::Right && self.settings.modal.is_none();

        #[cfg(target_os = "android")]
        let (home_label, overlay_on, a11y_on) = match &self.android.home_status {
            Some(status) => (
                status.home.clone().unwrap_or_else(|| "Select".to_owned()),
                status.overlay,
                status.accessibility,
            ),
            None => ("Checking".to_owned(), false, false),
        };
        #[cfg(not(target_os = "android"))]
        let (home_label, overlay_on, a11y_on) = ("Android TV".to_owned(), false, false);

        let mut pane = PaneBuilder::new();

        // Header
        pane.push(
            div()
                .flex_none()
                .pb(rems(0.5))
                .flex()
                .flex_col()
                .gap(rems(0.2))
                .child(section_eyebrow("SYSTEM & ROUTING", accent_rgb))
                .child(editorial_heading("Home & System"))
                .into_any_element(),
        );

        // LAUNCHER & HOME BUTTON heading
        pane.push(
            div()
                .flex_none()
                .pt(rems(0.4))
                .pb(rems(0.25))
                .px(rems(0.25))
                .child(section_heading("LAUNCHER & HOME BUTTON"))
                .into_any_element(),
        );

        // 2: Default Home App
        {
            let focused =
                right_focused && self.settings.focus_target == SettingsTarget::DefaultHome;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(rems(0.1))
                        .child(
                            div()
                                .text_size(rems(1.0625))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf6f4f0))
                                .child("Default Home App"),
                        ),
                )
                .child(status_pill(
                    &home_label,
                    home_label.contains("Screenroom"),
                    accent_rgb,
                ));
            pane.push_target(
                SettingsTarget::DefaultHome,
                modal_button("sr-sys:home", focused, row, cx, |home, window, cx| {
                    home.settings.focus_zone = SettingsFocusZone::Right;
                    home.settings.focus_target = SettingsTarget::DefaultHome;
                    home.settings.remember_focus(SettingsTarget::DefaultHome);
                    home.settings_activate(window, cx);
                })
                .into_any_element(),
            );
        }

        // 3: Display Over Other Apps
        {
            let focused =
                right_focused && self.settings.focus_target == SettingsTarget::OverlayPermission;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(rems(0.1))
                        .child(
                            div()
                                .text_size(rems(1.0625))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf6f4f0))
                                .child("Display Over Other Apps"),
                        )
                        .child(
                            div()
                                .text_size(rems(0.875))
                                .text_color(rgb(0x9aa7ba))
                                .child("Required for optional Home button fallback"),
                        ),
                )
                .child(status_pill(
                    if overlay_on { "Allowed" } else { "Off" },
                    overlay_on,
                    accent_rgb,
                ));
            pane.push_target(
                SettingsTarget::OverlayPermission,
                modal_button("sr-sys:overlay", focused, row, cx, |home, window, cx| {
                    home.settings.focus_zone = SettingsFocusZone::Right;
                    home.settings.focus_target = SettingsTarget::OverlayPermission;
                    home.settings
                        .remember_focus(SettingsTarget::OverlayPermission);
                    home.settings_activate(window, cx);
                })
                .into_any_element(),
            );
        }

        // 4: Accessibility Home Override
        {
            let focused = right_focused
                && self.settings.focus_target == SettingsTarget::AccessibilityOverride;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(rems(0.1))
                        .child(
                            div()
                                .text_size(rems(1.0625))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf6f4f0))
                                .child("Accessibility Home Override"),
                        )
                        .child(
                            div()
                                .text_size(rems(0.85))
                                .text_color(rgb(0x9aa7ba))
                                .child("Android TV 14 note: yields to HDMI-CEC One Touch Play; may require re-enabling after full reboot"),
                        ),
                )
                .child(status_pill(
                    if a11y_on { "Active" } else { "Off" },
                    a11y_on,
                    accent_rgb,
                ));
            pane.push_target(
                SettingsTarget::AccessibilityOverride,
                modal_button("sr-sys:a11y", focused, row, cx, |home, window, cx| {
                    home.settings.focus_zone = SettingsFocusZone::Right;
                    home.settings.focus_target = SettingsTarget::AccessibilityOverride;
                    home.settings
                        .remember_focus(SettingsTarget::AccessibilityOverride);
                    home.settings_activate(window, cx);
                })
                .into_any_element(),
            );
        }

        // DEVICE heading
        pane.push(
            div()
                .flex_none()
                .pt(rems(0.85))
                .pb(rems(0.25))
                .px(rems(0.25))
                .child(section_heading("DEVICE"))
                .into_any_element(),
        );

        // 6: Open Android TV System Settings
        {
            let focused =
                right_focused && self.settings.focus_target == SettingsTarget::AndroidSettings;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(rems(0.1))
                        .child(
                            div()
                                .text_size(rems(1.0625))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf6f4f0))
                                .child("Open Android TV System Settings"),
                        ),
                )
                .child(
                    div()
                        .text_size(rems(1.125))
                        .text_color(rgb(0x9aa7ba))
                        .child("›"),
                );
            pane.push_target(
                SettingsTarget::AndroidSettings,
                modal_button("sr-sys:android", focused, row, cx, |home, window, cx| {
                    home.settings.focus_zone = SettingsFocusZone::Right;
                    home.settings.focus_target = SettingsTarget::AndroidSettings;
                    home.settings
                        .remember_focus(SettingsTarget::AndroidSettings);
                    home.settings_activate(window, cx);
                })
                .into_any_element(),
            );
        }

        // BACKUP heading
        pane.push(
            div()
                .flex_none()
                .pt(rems(0.85))
                .pb(rems(0.25))
                .px(rems(0.25))
                .child(section_heading("BACKUP & RESTORE"))
                .into_any_element(),
        );

        // 7: Export backup
        {
            let focused =
                right_focused && self.settings.focus_target == SettingsTarget::BackupExport;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(rems(0.1))
                        .child(
                            div()
                                .text_size(rems(1.0625))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf6f4f0))
                                .child("Back Up to File…"),
                        )
                        .child(
                            div()
                                .text_size(rems(0.875))
                                .text_color(rgb(0x9aa7ba))
                                .child("Saves watchlist, rows, favorites, hidden items & settings as JSON"),
                        ),
                )
                .child(
                    div()
                        .text_size(rems(1.125))
                        .text_color(rgb(0x9aa7ba))
                        .child("›"),
                );
            pane.push_target(
                SettingsTarget::BackupExport,
                modal_button(
                    "sr-sys:backup-export",
                    focused,
                    row,
                    cx,
                    |home, window, cx| {
                        home.settings.focus_zone = SettingsFocusZone::Right;
                        home.settings.focus_target = SettingsTarget::BackupExport;
                        home.settings.remember_focus(SettingsTarget::BackupExport);
                        home.settings_activate(window, cx);
                    },
                )
                .into_any_element(),
            );
        }

        // 8: Import backup
        {
            let focused =
                right_focused && self.settings.focus_target == SettingsTarget::BackupImport;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(rems(0.1))
                        .child(
                            div()
                                .text_size(rems(1.0625))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf6f4f0))
                                .child("Restore from Backup…"),
                        )
                        .child(
                            div()
                                .text_size(rems(0.875))
                                .text_color(rgb(0x9aa7ba))
                                .child(
                                    "Replaces the current watchlist, rows, favorites & settings",
                                ),
                        ),
                )
                .child(
                    div()
                        .text_size(rems(1.125))
                        .text_color(rgb(0x9aa7ba))
                        .child("›"),
                );
            pane.push_target(
                SettingsTarget::BackupImport,
                modal_button(
                    "sr-sys:backup-import",
                    focused,
                    row,
                    cx,
                    |home, window, cx| {
                        home.settings.focus_zone = SettingsFocusZone::Right;
                        home.settings.focus_target = SettingsTarget::BackupImport;
                        home.settings.remember_focus(SettingsTarget::BackupImport);
                        home.settings_activate(window, cx);
                    },
                )
                .into_any_element(),
            );
        }

        // ADVANCED heading
        pane.push(
            div()
                .flex_none()
                .pt(rems(1.0))
                .pb(rems(0.25))
                .px(rems(0.25))
                .border_t_1()
                .border_color(rgba(0xffffff14))
                .child(section_eyebrow("ADVANCED", accent_rgb))
                .into_any_element(),
        );

        // 8: Graphics Backend
        {
            let focused =
                right_focused && self.settings.focus_target == SettingsTarget::GraphicsBackend;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(rems(0.1))
                        .child(
                            div()
                                .text_size(rems(1.0625))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf6f4f0))
                                .child("Graphics Backend"),
                        )
                        .child(
                            div()
                                .text_size(rems(0.875))
                                .text_color(rgb(0x9aa7ba))
                                .child("Takes effect after restarting Screenroom"),
                        ),
                )
                .child(cycler_pill(
                    self.preferences.graphics_backend.label(),
                    focused,
                ));
            pane.push_target(
                SettingsTarget::GraphicsBackend,
                modal_button("sr-sys:backend", focused, row, cx, |home, window, cx| {
                    home.settings.focus_zone = SettingsFocusZone::Right;
                    home.settings.focus_target = SettingsTarget::GraphicsBackend;
                    home.settings
                        .remember_focus(SettingsTarget::GraphicsBackend);
                    home.settings_activate(window, cx);
                })
                .into_any_element(),
            );
        }

        // 9: Media Cache Limit
        {
            let focused =
                right_focused && self.settings.focus_target == SettingsTarget::MediaCacheLimit;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(rems(0.1))
                        .child(
                            div()
                                .text_size(rems(1.0625))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf6f4f0))
                                .child("Media Cache Limit"),
                        )
                        .child(
                            div()
                                .text_size(rems(0.875))
                                .text_color(rgb(0x9aa7ba))
                                .child("Bound on artwork kept on disk · oldest evicted first, on-screen artwork never evicted"),
                        ),
                )
                .child(cycler_pill(
                    &format_bytes(self.preferences.media_cache_max_bytes),
                    focused,
                ));
            pane.push_target(
                SettingsTarget::MediaCacheLimit,
                modal_button(
                    "sr-sys:cache-limit",
                    focused,
                    row,
                    cx,
                    |home, window, cx| {
                        home.settings.focus_zone = SettingsFocusZone::Right;
                        home.settings.focus_target = SettingsTarget::MediaCacheLimit;
                        home.settings
                            .remember_focus(SettingsTarget::MediaCacheLimit);
                        home.settings_activate(window, cx);
                    },
                )
                .into_any_element(),
            );
        }

        // 10: Clear Artwork & TMDB Cache
        {
            let focused = right_focused && self.settings.focus_target == SettingsTarget::ClearCache;
            let bytes = self.preferences.media_cache_bytes;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(rems(0.1))
                        .child(
                            div()
                                .text_size(rems(1.0625))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf6f4f0))
                                .child("Clear Artwork & TMDB Cache"),
                        )
                        .child(
                            div()
                                .text_size(rems(0.875))
                                .text_color(rgb(0x9aa7ba))
                                .child(if bytes > 0 {
                                    format!(
                                        "{} cached on disk · select to clear",
                                        format_bytes(bytes)
                                    )
                                } else {
                                    "Cache is empty (0 B)".into()
                                }),
                        ),
                )
                .child(status_pill(
                    if bytes > 0 {
                        format_bytes(bytes)
                    } else {
                        "Clean".into()
                    }
                    .as_str(),
                    bytes > 0,
                    accent_rgb,
                ));
            pane.push_target(
                SettingsTarget::ClearCache,
                modal_button("sr-sys:cache", focused, row, cx, |home, window, cx| {
                    home.settings.focus_zone = SettingsFocusZone::Right;
                    home.settings.focus_target = SettingsTarget::ClearCache;
                    home.settings.remember_focus(SettingsTarget::ClearCache);
                    home.settings_activate(window, cx);
                })
                .into_any_element(),
            );
        }

        pane.finish()
    }

    fn render_credits_right_pane(
        &self,
        accent_rgb: [f32; 3],
    ) -> (Vec<AnyElement>, Vec<(SettingsTarget, usize)>) {
        let mut pane = PaneBuilder::new();

        // Header
        pane.push(
            div()
                .flex_none()
                .pb(rems(0.5))
                .flex()
                .flex_col()
                .gap(rems(0.2))
                .child(section_eyebrow("ABOUT SCREENROOM", accent_rgb))
                .child(editorial_heading("Credits & Licenses"))
                .into_any_element(),
        );

        // 1: Structured license & attribution blocks
        let blocks = [
            (
                "Screenroom · GPL-3.0-only",
                "Copyright © 2026 Givani Boekestijn. Free software licensed under the GNU General Public License, version 3 only.",
            ),
            (
                "Catalog & Attribution",
                "This product uses the TMDB API but is not endorsed or certified by TMDB. Digital availability data provided by JustWatch.",
            ),
            (
                "Open-Source Engine & Fonts",
                "Built with Rust, GPUI, gpui-wgpu, and AccessKit (Apache-2.0). Instrument Serif and Manrope are bundled under the SIL Open Font License 1.1.",
            ),
        ];

        let wallpaper_credits: Vec<_> = crate::wallpapers::PRESETS
            .iter()
            .map(|preset| preset.credit)
            .collect();

        // Structured license & attribution blocks
        pane.push_target(
            SettingsTarget::CreditsTop,
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(rems(0.85))
                .children(blocks.into_iter().map(|(heading, body)| {
                    div()
                        .pb(rems(0.7))
                        .border_b_1()
                        .border_color(rgba(0xffffff14))
                        .flex()
                        .flex_col()
                        .gap(rems(0.25))
                        .child(section_eyebrow(heading, accent_rgb))
                        .child(
                            div()
                                .text_size(rems(0.8125))
                                .line_height(rems(1.25))
                                .text_color(rgb(0xc8d2e0))
                                .child(body),
                        )
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(rems(0.4))
                        .child(section_eyebrow(
                            "Bundled Wallpapers · Unsplash License",
                            accent_rgb,
                        ))
                        .child(div().flex().flex_wrap().gap(rems(0.35)).children(
                            wallpaper_credits.into_iter().map(|credit| {
                                div()
                                    .w(gpui::relative(0.48))
                                    .text_size(rems(0.75))
                                    .text_color(rgb(0x9aa7ba))
                                    .child(credit)
                            }),
                        )),
                )
                .into_any_element(),
        );

        pane.finish()
    }

    fn render_settings_modal(&self, accent_rgb: [f32; 3], cx: &Context<Self>) -> Option<gpui::Div> {
        if let Some(modal) = self.render_home_rows_modal(accent_rgb, cx) {
            return Some(modal);
        }
        let Some(SettingsModal::PinnedAppOptions {
            app_id, selected, ..
        }) = &self.settings.modal
        else {
            return None;
        };
        let app_name = self
            .launcher
            .app(app_id)
            .map(|a| a.label.clone())
            .unwrap_or_else(|| "App".into());
        let idx = (*selected).min(1);
        let id_move = app_id.clone();
        let id_unpin = app_id.clone();

        let sheet = modal_dialog_frame(28.0, 1.0)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(rems(0.2))
                    .child(section_eyebrow("APP OPTIONS", accent_rgb))
                    .child(editorial_heading(&app_name)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(rems(0.25))
                    .child(modal_button(
                        "sr-pin-opt:move",
                        idx == 0,
                        hairline_row(idx == 0, false, accent_rgb)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(rems(1.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xf6f4f0))
                                            .child("Move favorite"),
                                    )
                                    .child(
                                        div()
                                            .text_size(rems(0.8125))
                                            .text_color(rgb(0x9aa7ba))
                                            .child("Shift position left or right on Home"),
                                    ),
                            )
                            .child(div().text_color(rgb(0x9aa7ba)).child("›")),
                        cx,
                        move |home, _, cx| {
                            home.enter_favorites_move_mode(&id_move, cx);
                            cx.notify();
                        },
                    ))
                    .child(modal_button(
                        "sr-pin-opt:unpin",
                        idx == 1,
                        hairline_row(idx == 1, false, accent_rgb)
                            .child(
                                div()
                                    .text_size(rems(1.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xfca5a5))
                                    .child("Unpin from Home"),
                            )
                            .child(div().text_color(rgb(0x9aa7ba)).child("›")),
                        cx,
                        move |home, window, cx| {
                            home.toggle_pin_app_action(&id_unpin, window, cx);
                            home.settings.close_modal();
                            cx.notify();
                        },
                    )),
            );

        Some(modal_scrim(1.0).child(sheet))
    }
}

#[cfg(test)]
mod tests {
    use super::composite_over_rgba;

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
    fn pane_builder_records_exact_child_indices_for_targets() {
        use super::PaneBuilder;
        use screenroom_core::settings::SettingsTarget;

        let empty: PaneBuilder<&'static str> = PaneBuilder::new();
        let (children, targets) = empty.finish();
        assert!(children.is_empty());
        assert!(targets.is_empty());

        let mut pane = PaneBuilder::new();
        pane.push("header");
        pane.push_target(SettingsTarget::WallpaperStrip, "wallpaper");
        pane.push("subheading");
        pane.push_target(SettingsTarget::AmbientGlow, "glow");
        pane.push_target(SettingsTarget::ReduceMotion, "motion");
        let (children, targets) = pane.finish();
        assert_eq!(
            children,
            vec!["header", "wallpaper", "subheading", "glow", "motion"]
        );
        assert_eq!(
            targets,
            vec![
                (SettingsTarget::WallpaperStrip, 1),
                (SettingsTarget::AmbientGlow, 3),
                (SettingsTarget::ReduceMotion, 4),
            ]
        );
    }
}
