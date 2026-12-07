use gpui::{
    Context, Entity, Focusable, IntoElement, Subscription, Task, Window, div, prelude::*, rgb,
};
use gpui_kit::component::input::{Input, InputContentType, InputEvent, InputState};

use crate::Home;

pub struct TokenPanel {
    input: Entity<InputState>,
    selection: usize,
    status: String,
    update: Option<Task<()>>,
    _input_events: Subscription,
}

impl TokenPanel {
    pub fn is_updating(&self) -> bool {
        self.update.is_some()
    }

    pub fn new(window: &mut Window, cx: &mut Context<Home>) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("TMDB read access token")
        });
        let events = cx.subscribe_in(&input, window, |home, _, event, window, cx| match event {
            InputEvent::Focus => gpui_mobile::show_keyboard(),
            InputEvent::Blur => gpui_mobile::hide_keyboard(),
            InputEvent::PressEnter { .. } => {
                home.token_panel.selection = 1;
                home.keyboard_focus.focus(window, cx);
                cx.notify();
            }
            _ => {}
        });
        Self {
            input,
            selection: 0,
            status: String::new(),
            update: None,
            _input_events: events,
        }
    }

    pub fn editing(&self) -> bool {
        self.selection == 0
    }

    pub fn element(&self, entrance: f32, cx: &Context<Home>) -> impl IntoElement {
        crate::settings::modal_scrim(entrance).child(
            crate::settings::modal_dialog_frame(30.0, entrance)
                .child(crate::settings::panel_heading("TMDB access token"))
                .child(
                    div()
                        .text_size(gpui::rems(0.8125))
                        .text_color(rgb(0x9ca6b6))
                        .child("Paste a TMDB v4 read access token to load Trending shelves and artwork."),
                )
                .child(Input::new(&self.input).content_type(InputContentType::Password))
                .children(
                    ["Save token", "Remove saved token"]
                        .into_iter()
                        .enumerate()
                        .map(|(index, label)| {
                            let selected = self.selection == index + 1;
                            crate::modal_button(
                                label,
                                selected,
                                crate::settings::dialog_action_row(label, selected, None),
                                cx,
                                move |home, window, cx| {
                                    if home.navigation.route()
                                        == &screenroom_core::navigation::Route::TmdbToken
                                    {
                                        home.token_panel.selection = index + 1;
                                        home.keyboard_focus.focus(window, cx);
                                        home.save_tmdb_token(window, cx);
                                    }
                                },
                            )
                        }),
                )
                .when(!self.status.is_empty(), |panel| {
                    panel.child(
                        div()
                            .text_size(gpui::rems(0.8125))
                            .text_color(rgb(0xc8d2e0))
                            .child(self.status.clone()),
                    )
                }),
        )
    }
}

impl Home {
    pub fn open_tmdb_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.navigation
            .open(screenroom_core::navigation::Route::TmdbToken);
        self.token_panel.selection = 0;
        self.token_panel.status.clear();
        self.token_panel
            .input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.token_panel
            .input
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    pub fn token_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match key {
            "up" | "down" => {
                let previous = self.token_panel.selection;
                self.token_panel.selection = if key == "up" {
                    previous.saturating_sub(1)
                } else {
                    (previous + 1).min(2)
                };
                if self.token_panel.selection == 0 {
                    self.token_panel
                        .input
                        .read(cx)
                        .focus_handle(cx)
                        .focus(window, cx);
                } else {
                    self.keyboard_focus.focus(window, cx);
                }
            }
            "escape" if self.token_panel.selection == 0 => {
                self.token_panel.selection = 1;
                self.keyboard_focus.focus(window, cx);
            }
            "escape" => {
                self.close_tmdb_token(window, cx);
                self.navigation.back();
            }
            _ => return false,
        }
        self.select_press = None;
        cx.notify();
        true
    }

    pub fn close_tmdb_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keyboard_focus.focus(window, cx);
        self.token_panel
            .input
            .update(cx, |input, cx| input.set_value("", window, cx));
    }

    pub fn save_tmdb_token(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.token_panel.update.is_some() || self.token_panel.selection == 0 {
            return;
        }
        let removing = self.token_panel.selection == 2;
        let token = if removing {
            String::new()
        } else {
            let value = self.token_panel.input.read(cx).value();
            let trimmed = value.trim();
            if trimmed.is_empty()
                || trimmed.len() > 2048
                || !trimmed
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
            {
                self.token_panel.status = "Enter a valid TMDB read access token".into();
                cx.notify();
                return;
            }
            trimmed.to_owned()
        };
        self.catalog.reset();
        self.sync_shelves();
        let save = cx
            .background_executor()
            .spawn(async move { crate::catalog::save_tmdb_token(&token) });
        self.token_panel.status = "Updating saved token".into();
        self.token_panel.update = Some(cx.spawn_in(window, async move |home, cx| {
            let saved = save.await.is_ok();
            let _ = cx.update(|window, cx| {
                let _ = home.update(cx, |home, cx| {
                    home.token_panel.update = None;
                    if saved {
                        home.catalog.invalidate_artwork_matches();
                        home.media_artwork.invalidate_requests();
                        home.token_panel
                            .input
                            .update(cx, |input, cx| input.set_value("", window, cx));
                    }
                    home.token_panel.status = if saved {
                        if removing {
                            "Saved token removed"
                        } else {
                            "Token saved"
                        }
                    } else {
                        "Could not update the saved token"
                    }
                    .into();
                    home.refresh_catalog(window, cx);
                    cx.notify();
                });
            });
        }));
        cx.notify();
    }
}
