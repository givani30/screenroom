//! Isolated editorial hero stage for Screenroom Home.
//!
//! Renders two distinct visual modes so the interface stays calm on Apps/Toolbar
//! while surfacing rich cinema context when browsing Media shelves.

use std::time::Instant;

use gpui::{
    Context, FontWeight, IntoElement, Render, Window, div, prelude::*, px, rems, rgb, rgba,
};
use screenroom_core::{
    color::AmbientPalette,
    motion::{ColorLerp, MotionTokens, ease_out_cubic},
};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum HeroContent {
    /// Clean Earth view (Toolbar focused, or Favorites app tile with a banner).
    Empty,
    /// Quiet Apps view (Favorites icon-only tile or "Choose favorites" target): understated app title over Earth.
    App { title: String },
    /// Cinematic Media view (Continue Watching, Trending, Recommended).
    Media {
        eyebrow: String,
        title: String,
        metadata: String,
        synopsis: Option<String>,
        accent_rgb: [f32; 3],
    },
}

impl HeroContent {
    fn same_identity(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Empty, Self::Empty) => true,
            (Self::App { title: a, .. }, Self::App { title: b, .. }) => a == b,
            (
                Self::Media {
                    eyebrow: e1,
                    title: t1,
                    ..
                },
                Self::Media {
                    eyebrow: e2,
                    title: t2,
                    ..
                },
            ) => e1 == e2 && t1 == t2,
            _ => false,
        }
    }
}

pub(crate) struct HeroStage {
    content: HeroContent,
    hero_height_rem: f32,
    started: Option<Instant>,
    accent: ColorLerp,
    cached_eyebrow: String,
    cached_synopsis: Option<String>,
    reduce_motion: bool,
}

impl HeroStage {
    pub fn new() -> Self {
        Self {
            content: HeroContent::Empty,
            hero_height_rem: 14.0,
            started: None,
            accent: ColorLerp::new(
                AmbientPalette::neutral().accent,
                MotionTokens::AMBIENT_COLOR,
            ),
            cached_eyebrow: String::new(),
            cached_synopsis: None,
            reduce_motion: false,
        }
    }

    pub fn set(
        &mut self,
        content: HeroContent,
        hero_height_rem: f32,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) {
        self.reduce_motion = reduce_motion;
        let identity_changed = !self.content.same_identity(&content);
        let content_changed = self.content != content;
        let height_changed = (self.hero_height_rem - hero_height_rem).abs() > 0.05;
        let now = Instant::now();
        let reduce_motion = self.reduce_motion || cx.reduce_motion();
        if let HeroContent::Media { accent_rgb, .. } = &content {
            self.accent
                .retarget(*accent_rgb, now, MotionTokens::FRAME_LEAD, reduce_motion);
        }
        if !content_changed && !height_changed && self.accent.is_settled() {
            return;
        }
        if identity_changed && !matches!(content, HeroContent::Empty) {
            self.started = Some(now);
        } else if matches!(content, HeroContent::Empty) {
            self.started = None;
        }
        if content_changed || height_changed {
            match &content {
                HeroContent::Media {
                    eyebrow,
                    title,
                    synopsis,
                    ..
                } => {
                    let long_title = title.chars().count() > 24;
                    let synopsis_chars = if long_title { 64 } else { 118 };
                    self.cached_eyebrow = eyebrow.to_uppercase();
                    self.cached_synopsis = synopsis
                        .as_deref()
                        .map(|text| truncate_words(text, synopsis_chars));
                }
                _ => {
                    self.cached_eyebrow.clear();
                    self.cached_synopsis = None;
                }
            }
            self.content = content;
            self.hero_height_rem = hero_height_rem;
        }
        cx.notify();
    }
}

impl Render for HeroStage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if matches!(self.content, HeroContent::Empty) {
            return div().into_any_element();
        }

        let now = Instant::now();
        let reduce_motion = self.reduce_motion || cx.reduce_motion();
        let progress = match self.started {
            Some(started) if !reduce_motion => {
                let elapsed = (now + MotionTokens::FRAME_LEAD).saturating_duration_since(started);
                let raw = elapsed.as_secs_f32() / MotionTokens::HERO_COPY.as_secs_f32();
                if raw >= 1.0 {
                    self.started = None;
                    1.0
                } else {
                    ease_out_cubic(raw)
                }
            }
            _ => {
                self.started = None;
                1.0
            }
        };
        let live_accent = self
            .accent
            .sample(now, MotionTokens::FRAME_LEAD, reduce_motion);
        if self.started.is_some() || !self.accent.is_settled() {
            window.request_animation_frame();
        }

        let opacity = 0.14 + 0.86 * progress;
        let slide_y = 6.0 * (1.0 - progress);
        let compact = self.hero_height_rem < 11.5;
        let show_synopsis = self.hero_height_rem >= 12.2;

        let body = match &self.content {
            HeroContent::Empty => div(),
            HeroContent::App { title } => {
                let title_rem = if compact { 1.4375 } else { 1.875 };
                div()
                    .max_w(rems(28.0))
                    .text_size(rems(title_rem))
                    .line_height(rems(title_rem * 1.12))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0xf4f2ee))
                    .line_clamp(1)
                    .child(title.clone())
            }
            HeroContent::Media {
                title, metadata, ..
            } => {
                let long_title = title.chars().count() > 24;
                let title_rem = if self.hero_height_rem < 11.0 {
                    1.9
                } else if long_title {
                    2.25
                } else if self.hero_height_rem < 14.0 {
                    2.5
                } else {
                    2.875
                };
                let title_lines = if self.hero_height_rem < 11.0 { 1 } else { 2 };
                let synopsis_lines = if long_title { 1 } else { 2 };
                let accent = AmbientPalette::to_rgb_u32(live_accent);
                div()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap(rems(if compact { 0.2 } else { 0.34 }))
                    .w(gpui::relative(0.50))
                    .max_w(rems(32.0))
                    .child(
                        div()
                            .text_size(rems(0.72))
                            .line_height(rems(1.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(accent))
                            .truncate()
                            .child(self.cached_eyebrow.clone()),
                    )
                    .child(
                        div()
                            .font_family(crate::theme::SERIF_FONT)
                            .text_size(rems(title_rem))
                            .line_height(rems(title_rem * 1.04))
                            .text_color(rgb(0xf6f4f0))
                            .line_clamp(title_lines)
                            .child(title.clone()),
                    )
                    .when(!metadata.is_empty(), |stage| {
                        stage.child(
                            div()
                                .text_size(rems(0.875))
                                .line_height(rems(1.18))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(0xd4dce8))
                                .truncate()
                                .child(metadata.clone()),
                        )
                    })
                    .when(show_synopsis, |stage| {
                        stage.when_some(self.cached_synopsis.as_ref(), |stage, text| {
                            stage.child(
                                div()
                                    .max_w(rems(30.0))
                                    .text_size(rems(0.875))
                                    .line_height(rems(1.38))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(rgba(0xc8d2e0b8))
                                    .line_clamp(synopsis_lines)
                                    .child(text.clone()),
                            )
                        })
                    })
            }
        };

        body.opacity(opacity)
            .pt(px(slide_y))
            .mb(px(-slide_y))
            .into_any_element()
    }
}

/// Truncates prose cleanly on a word boundary with an ellipsis so GPUI line
/// clamping never slices a glyph in half at the container edge.
fn truncate_words(text: &str, max_chars: usize) -> String {
    let cleaned = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.chars().count() <= max_chars {
        return cleaned;
    }
    let mut out = String::new();
    for word in cleaned.split(' ') {
        let next_len = if out.is_empty() {
            word.chars().count()
        } else {
            out.chars().count() + 1 + word.chars().count()
        };
        if next_len > max_chars.saturating_sub(1) {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    let trimmed = out.trim_end_matches([',', '.', ';', ':', '-', '—']);
    format!("{trimmed}…")
}
