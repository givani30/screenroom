use std::sync::LazyLock;
use std::time::{Duration, Instant};

use gpui::{
    Context, Entity, Focusable, IntoElement, Subscription, Task, Window, div, prelude::*, rgb,
};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use screenroom_media::jellyfin::{Jellyfin, ResumeItem};
use tokio::runtime::Runtime;
use tokio_util::task::AbortOnDropHandle;

use crate::android;

pub(crate) static MEDIA_RUNTIME: LazyLock<Result<Runtime, std::io::Error>> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
});

#[derive(Clone, Copy, PartialEq, Eq)]
enum Control {
    Address,
    Connect,
    Disconnect,
}

pub struct JellyfinPanel {
    input: Entity<InputState>,
    control: Control,
    pub items: Vec<ResumeItem>,
    status: String,
    paired: bool,
    updated_at: Option<Instant>,
    entered: bool,
    refresh: Option<Task<()>>,
    pairing: Option<Task<()>>,
    _input_event: Subscription,
}

impl JellyfinPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://jellyfin.example.com"));
        let input_event = cx.subscribe_in(&input, window, |panel, _, event, _, cx| {
            match event {
                InputEvent::Focus => {
                    panel.control = Control::Address;
                    gpui_mobile::show_keyboard();
                }
                InputEvent::Blur => gpui_mobile::hide_keyboard(),
                _ => {}
            }
            cx.notify();
        });
        Self {
            input,
            control: Control::Connect,
            items: Vec::new(),
            status: "No Jellyfin account connected".into(),
            paired: false,
            updated_at: None,
            entered: false,
            refresh: None,
            pairing: None,
            _input_event: input_event,
        }
    }

    pub fn force_refresh(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.updated_at = None;
        self.refresh(window, cx);
    }

    pub fn refresh(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.refresh.is_some()
            || self
                .updated_at
                .is_some_and(|time| time.elapsed() < Duration::from_secs(300))
        {
            return;
        }
        let Ok(runtime) = &*MEDIA_RUNTIME else {
            self.status = "Could not start the media runtime".into();
            cx.notify();
            return;
        };
        let (cached_sender, cached_receiver) = async_channel::bounded(1);
        let request = AbortOnDropHandle::new(runtime.spawn(async move {
            let mut configured = tokio::task::spawn_blocking(android::jellyfin_settings)
                .await
                .map_err(|error| error.to_string())??;
            let credentials = configured.credentials();
            if credentials.is_some()
                && let Some(items) = configured
                    .resume
                    .as_deref()
                    .and_then(|value| serde_json::from_str::<Vec<ResumeItem>>(value).ok())
            {
                let _ = cached_sender.try_send(items);
            }
            drop(cached_sender);
            let response = match credentials {
                Some(credentials) => Some(
                    match Jellyfin::new(&configured.address, &configured.device_id) {
                        Ok(client) => {
                            let items = client
                                .resume(&credentials)
                                .await
                                .map_err(|error| error.to_string());
                            if let Ok(items) = &items
                                && let Ok(payload) = serde_json::to_string(items)
                            {
                                let address = configured.address.clone();
                                let _ = tokio::task::spawn_blocking(move || {
                                    android::save_jellyfin_resume(
                                        &address,
                                        &credentials.user_id,
                                        &payload,
                                    )
                                })
                                .await;
                            }
                            items
                        }
                        Err(error) => Err(error.to_string()),
                    },
                ),
                None => None,
            };
            Ok::<_, String>((configured.address, response))
        }));
        self.refresh = Some(cx.spawn_in(window, async move |panel, cx| {
            if let Ok(items) = cached_receiver.recv().await {
                let _ = panel.update(cx, |panel, cx| {
                    if panel.items.is_empty() {
                        panel.items = items;
                        panel.paired = true;
                        panel.status = "Using cached Jellyfin activity".into();
                        cx.notify();
                    }
                });
            }
            let outcome = request
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result);
            let _ = cx.update(|window, cx| {
                let _ = panel.update(cx, |panel, cx| {
                    panel.refresh = None;
                    panel.updated_at = Some(Instant::now());
                    match outcome {
                        Ok((address, outcome)) => {
                            if !panel.entered {
                                panel
                                    .input
                                    .update(cx, |input, cx| input.set_value(address, window, cx));
                            }
                            panel.paired = outcome.is_some();
                            match outcome {
                                Some(Ok(items)) => {
                                    panel.items = items;
                                    panel.status = "Connected".into();
                                }
                                Some(Err(error)) => {
                                    panel.status = format!("Jellyfin unavailable · {error}")
                                }
                                None => {
                                    panel.items.clear();
                                    panel.status = "No Jellyfin account connected".into();
                                }
                            }
                        }
                        Err(_) => panel.status = "Could not load stored Jellyfin settings".into(),
                    }
                    cx.notify();
                });
            });
        }));
    }

    pub fn enter(&mut self, cx: &mut Context<Self>) {
        self.entered = true;
        self.control = Control::Connect;
        cx.notify();
    }

    pub fn exit(&mut self, cx: &mut Context<Self>) {
        self.entered = false;
        if self.pairing.take().is_some() {
            self.status = "Quick Connect canceled".into();
        }
        cx.notify();
    }

    pub fn move_focus(
        &mut self,
        direction: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.control = match (self.control, direction) {
            (Control::Address, "down") => Control::Connect,
            (Control::Connect, "up") => Control::Address,
            (Control::Connect, "down" | "right") if self.paired => Control::Disconnect,
            (Control::Disconnect, "up" | "left") => Control::Connect,
            (_, "up" | "down") => return true,
            _ => return false,
        };
        if self.control == Control::Address {
            self.input.read(cx).focus_handle(cx).focus(window, cx);
        }
        cx.notify();
        true
    }

    pub fn editing(&self) -> bool {
        self.control == Control::Address
    }

    pub fn close_input(&mut self, cx: &mut Context<Self>) {
        self.control = Control::Connect;
        cx.notify();
    }

    pub fn select(&mut self, window: &Window, cx: &mut Context<Self>) {
        match self.control {
            Control::Address => {}
            Control::Connect if self.pairing.is_some() => {
                self.pairing = None;
                self.status = "Quick Connect canceled".into();
                cx.notify();
            }
            Control::Connect => self.pair(window, cx),
            Control::Disconnect => {
                let disconnect = cx
                    .background_executor()
                    .spawn(async { android::disconnect_jellyfin() });
                self.pairing = None;
                self.refresh = None;
                self.refresh = Some(cx.spawn_in(window, async move |this, cx| {
                    let result = disconnect.await;
                    let _ = this.update(cx, |panel, cx| {
                        panel.refresh = None;
                        if result.is_ok() {
                            panel.items.clear();
                            panel.paired = false;
                            panel.control = Control::Connect;
                            panel.status = "No Jellyfin account connected".into();
                        } else {
                            panel.status = "Could not disconnect Jellyfin".into();
                        }
                        cx.notify();
                    });
                }));
            }
        }
    }

    fn pair(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Ok(runtime) = &*MEDIA_RUNTIME else {
            self.status = "Could not start the media runtime".into();
            cx.notify();
            return;
        };
        let value = self.input.read(cx).value();
        let address = value.trim().trim_end_matches('/').to_owned();
        self.status = "Requesting Quick Connect code".into();
        let (code_sender, code_receiver) = async_channel::bounded(1);
        let request = AbortOnDropHandle::new(runtime.spawn(async move {
            let config = tokio::task::spawn_blocking(android::jellyfin_settings)
                .await
                .map_err(|error| error.to_string())??;
            let jellyfin =
                Jellyfin::new(&address, &config.device_id).map_err(|error| error.to_string())?;
            let pairing = jellyfin
                .start_pairing()
                .await
                .map_err(|error| error.to_string())?;
            code_sender
                .send(pairing.code.clone())
                .await
                .map_err(|_| "Pairing canceled".to_owned())?;
            drop(code_sender);
            let credentials = jellyfin
                .finish_pairing(pairing)
                .await
                .map_err(|error| error.to_string())?;
            tokio::task::spawn_blocking(move || android::save_jellyfin(&address, credentials))
                .await
                .map_err(|error| error.to_string())?
        }));
        self.pairing = Some(cx.spawn_in(window, async move |panel, cx| {
            if let Ok(code) = code_receiver.recv().await {
                let _ = panel.update(cx, |panel, cx| {
                    panel.status = format!("Quick Connect code · {code}");
                    cx.notify();
                });
            }
            let result = request
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result);
            let _ = cx.update(|window, cx| {
                let _ = panel.update(cx, |panel, cx| {
                    panel.pairing = None;
                    match result {
                        Ok(()) => {
                            panel.paired = true;
                            panel.status = "Connected".into();
                            panel.updated_at = None;
                            panel.refresh(window, cx);
                        }
                        Err(error) => panel.status = format!("Quick Connect · {error}"),
                    }
                    cx.notify();
                });
            });
        }));
        cx.notify();
    }

    pub fn element(&self, cx: &Context<crate::Home>) -> impl IntoElement {
        let connect = if self.pairing.is_some() {
            "Cancel pairing"
        } else {
            "Quick Connect"
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child("Jellyfin")
            .child(Input::new(&self.input))
            .child(self.status.clone())
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(self.action_button(connect, Control::Connect, cx))
                    .when(self.paired, |row| {
                        row.child(self.action_button("Disconnect", Control::Disconnect, cx))
                    }),
            )
    }

    fn action_button(
        &self,
        label: &'static str,
        action: Control,
        cx: &Context<crate::Home>,
    ) -> impl IntoElement {
        let selected = self.control == action;
        crate::modal_button(
            label,
            selected,
            control(label, selected),
            cx,
            move |home, window, cx| {
                if home.navigation.route() == &screenroom_core::navigation::Route::Jellyfin {
                    home.keyboard_focus.focus(window, cx);
                    home.jellyfin.update(cx, |panel, cx| {
                        panel.control = action;
                        panel.select(window, cx);
                    });
                }
            },
        )
    }
}

fn control(label: &str, selected: bool) -> impl IntoElement {
    div()
        .px_4()
        .py_2()
        .rounded_md()
        .bg(rgb(if selected { 0x3e4c61 } else { 0x292f39 }))
        .child(label.to_owned())
}
