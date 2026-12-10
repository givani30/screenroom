//! The TMDB Row Editor: draft option tables, field cycling, the two-pane
//! editor render, preview samples, and its headless keystroke tests.

use gpui::{
    AnyElement, Context, FontWeight, Window, div, linear_color_stop, linear_gradient, prelude::*,
    px, rems, rgb, rgba,
};
use screenroom_core::{
    rows::{
        RowDefinition, RowSource, TMDB_WATCH_PROVIDERS, TmdbMediaType, TmdbPreset, TmdbRowSpec,
        TmdbSortOrder, next_row_id, tmdb_genres_for_media_type, tmdb_sort_orders_for_media_type,
        tmdb_supports_region,
    },
    settings::{
        SettingsFocusZone, SettingsModal, SettingsSubView, SettingsTarget, TmdbDraft,
        TmdbEditorField,
    },
};

use crate::{
    Home,
    modals::modal_button,
    ten_foot::{cycler_pill, editorial_heading, hairline_row, section_eyebrow, status_pill},
};

const PRESETS: &[TmdbPreset] = &[
    TmdbPreset::Trending,
    TmdbPreset::Popular,
    TmdbPreset::TopRated,
    TmdbPreset::Upcoming,
    TmdbPreset::Discover,
];

const MEDIA_TYPES: &[TmdbMediaType] = &[
    TmdbMediaType::Movie,
    TmdbMediaType::Tv,
    TmdbMediaType::Mixed,
];

const YEAR_OPTIONS: &[Option<u16>] = &[
    None,
    Some(1980),
    Some(1990),
    Some(2000),
    Some(2010),
    Some(2015),
    Some(2020),
    Some(2022),
    Some(2024),
    Some(2025),
    Some(2026),
];

const RATING_OPTIONS: &[Option<f32>] = &[
    None,
    Some(5.0),
    Some(6.0),
    Some(6.5),
    Some(7.0),
    Some(7.5),
    Some(8.0),
    Some(8.5),
];

const VOTE_OPTIONS: &[Option<u32>] = &[None, Some(50), Some(100), Some(250), Some(500), Some(1000)];

const REGION_OPTIONS: &[Option<&str>] = &[
    None,
    Some("US"),
    Some("GB"),
    Some("NL"),
    Some("DE"),
    Some("FR"),
    Some("JP"),
    Some("CA"),
    Some("AU"),
];

const LIMIT_OPTIONS: &[u8] = &[10, 15, 20, 30, 40];

impl Home {
    fn tmdb_fields_for(draft: &TmdbDraft) -> Vec<TmdbEditorField> {
        let mut fields = vec![
            TmdbEditorField::Title,
            TmdbEditorField::Preset,
            TmdbEditorField::MediaType,
        ];
        if draft.spec.preset == TmdbPreset::Discover {
            fields.extend([
                TmdbEditorField::SortOrder,
                TmdbEditorField::Genres,
                TmdbEditorField::YearMin,
                TmdbEditorField::YearMax,
                TmdbEditorField::MinRating,
                TmdbEditorField::MinVotes,
                TmdbEditorField::WatchProviders,
            ]);
        }
        if tmdb_supports_region(draft.spec.preset, draft.spec.media_type) {
            fields.push(TmdbEditorField::Region);
        }
        fields.push(TmdbEditorField::Limit);
        fields.push(TmdbEditorField::Save);
        fields.push(TmdbEditorField::Cancel);
        fields
    }

    pub(crate) fn open_tmdb_editor(
        &mut self,
        row_id: Option<String>,
        return_target: SettingsTarget,
        cx: &mut Context<Self>,
    ) {
        let draft = if let Some(id) = &row_id {
            let Some(row) = self.preferences.rows.iter().find(|r| r.id == *id) else {
                return;
            };
            let RowSource::Tmdb(spec) = &row.source else {
                return;
            };
            TmdbDraft {
                editing_row_id: Some(id.clone()),
                spec: spec.clone(),
                custom_title: Some(row.title.clone()),
            }
        } else {
            TmdbDraft {
                editing_row_id: None,
                spec: TmdbRowSpec::default(),
                custom_title: None,
            }
        };
        self.settings.modal = None;
        self.settings.sub_view = Some(SettingsSubView::TmdbEditor {
            draft,
            return_target,
        });
        self.settings.focus_zone = SettingsFocusZone::Right;
        self.settings.focus_target = SettingsTarget::TmdbField(TmdbEditorField::Title);
        self.settings_scroll_reset();
        self.trigger_settings_pane_enter(cx);
        cx.notify();
    }

    pub(crate) fn commit_tmdb_title_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(SettingsModal::TmdbTitle { .. }) = self.settings.modal {
            let value = self.settings_ui.row_name_input.read(cx).value();
            let trimmed = value.trim().to_owned();
            if let Some(SettingsSubView::TmdbEditor { draft, .. }) = self.settings.sub_view.as_mut()
            {
                draft.custom_title = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                };
            }
            self.settings.close_modal();
            self.keyboard_focus.focus(window, cx);
            cx.notify();
        }
    }

    pub(crate) fn save_tmdb_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(SettingsSubView::TmdbEditor { draft, .. }) = self.settings.sub_view.take() else {
            return;
        };
        let clean_spec = draft.spec.sanitized();
        let title = draft
            .custom_title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| clean_spec.suggested_title());

        let is_edit = draft.editing_row_id.is_some();
        let saved_id = if let Some(existing_id) = draft.editing_row_id {
            if let Some(row) = self
                .preferences
                .rows
                .iter_mut()
                .find(|r| r.id == existing_id)
            {
                row.title = title.clone();
                row.source = RowSource::Tmdb(clean_spec.clone());
            }
            self.catalog.invalidate_row(&existing_id);
            #[cfg(target_os = "linux")]
            self.catalog.set_demo_row(
                existing_id.clone(),
                crate::demo::entries_for_tmdb_spec(&clean_spec),
            );
            existing_id
        } else {
            let id = next_row_id(&self.preferences.rows, "tmdb");
            self.preferences.rows.push(RowDefinition {
                id: id.clone(),
                title: title.clone(),
                enabled: true,
                source: RowSource::Tmdb(clean_spec.clone()),
            });
            #[cfg(target_os = "linux")]
            self.catalog
                .set_demo_row(id.clone(), crate::demo::entries_for_tmdb_spec(&clean_spec));
            id
        };

        let target = SettingsTarget::ActiveRow(saved_id);
        self.settings.modal = None;
        self.settings.focus_zone = SettingsFocusZone::Right;
        self.settings.focus_target = target.clone();
        self.settings.remember_focus(target);
        self.apply_preferences(window, cx);
        self.trigger_settings_pane_enter(cx);
        self.show_settings_toast(
            if is_edit {
                format!("Updated \"{title}\"")
            } else {
                format!("Added \"{title}\" to Home")
            },
            cx,
        );
    }

    pub(crate) fn cycle_tmdb_editor_field(
        &mut self,
        field: TmdbEditorField,
        forward: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(SettingsSubView::TmdbEditor { draft, .. }) = self.settings.sub_view.as_mut()
        else {
            return;
        };
        match field {
            TmdbEditorField::Preset => {
                draft.spec.preset = cycle_slice(PRESETS, &draft.spec.preset, forward);
                if !tmdb_supports_region(draft.spec.preset, draft.spec.media_type) {
                    draft.spec.region = None;
                }
            }
            TmdbEditorField::MediaType => {
                draft.spec.media_type = cycle_slice(MEDIA_TYPES, &draft.spec.media_type, forward);
                draft.spec.retain_valid_genres();
                if !tmdb_supports_region(draft.spec.preset, draft.spec.media_type) {
                    draft.spec.region = None;
                }
            }
            TmdbEditorField::SortOrder => {
                let sorts = tmdb_sort_orders_for_media_type(draft.spec.media_type);
                draft.spec.sort_order = cycle_slice(sorts, &draft.spec.sort_order, forward);
            }
            TmdbEditorField::YearMin => {
                draft.spec.year_min = cycle_slice(YEAR_OPTIONS, &draft.spec.year_min, forward);
                if let (Some(min), Some(max)) = (draft.spec.year_min, draft.spec.year_max)
                    && min > max
                {
                    draft.spec.year_max = Some(min);
                }
            }
            TmdbEditorField::YearMax => {
                draft.spec.year_max = cycle_slice(YEAR_OPTIONS, &draft.spec.year_max, forward);
                if let (Some(min), Some(max)) = (draft.spec.year_min, draft.spec.year_max)
                    && max < min
                {
                    draft.spec.year_min = Some(max);
                }
            }
            TmdbEditorField::MinRating => {
                draft.spec.min_rating =
                    cycle_slice(RATING_OPTIONS, &draft.spec.min_rating, forward);
            }
            TmdbEditorField::MinVotes => {
                draft.spec.min_votes = cycle_slice(VOTE_OPTIONS, &draft.spec.min_votes, forward);
            }
            TmdbEditorField::Region => {
                let mut current = draft.spec.region.as_deref();
                current = cycle_slice(REGION_OPTIONS, &current, forward);
                draft.spec.region = current.map(str::to_owned);
            }
            TmdbEditorField::Limit => {
                draft.spec.limit = cycle_slice(LIMIT_OPTIONS, &draft.spec.limit, forward);
            }
            _ => {}
        }
        cx.notify();
    }

    pub(crate) fn render_tmdb_editor_right_pane(
        &self,
        accent_rgb: [f32; 3],
        cx: &Context<Self>,
    ) -> (Vec<AnyElement>, Vec<(SettingsTarget, usize)>) {
        let Some(SettingsSubView::TmdbEditor { draft, .. }) = &self.settings.sub_view else {
            return (Vec::new(), Vec::new());
        };
        let right_focused =
            self.settings.focus_zone == SettingsFocusZone::Right && self.settings.modal.is_none();
        let is_edit = draft.editing_row_id.is_some();
        let title_display = draft.title();
        let summary = draft.spec.summary();
        let preview_items = tmdb_preview_samples(&draft.spec);
        let fields = Self::tmdb_fields_for(draft);

        let mut pane = crate::settings::PaneBuilder::new();

        // Header
        pane.push(
            div()
                .flex_none()
                .pb(rems(0.5))
                .flex()
                .flex_col()
                .gap(rems(0.2))
                .child(section_eyebrow(
                    if is_edit {
                        "HOME ROWS › EDIT TMDB ROW"
                    } else {
                        "HOME ROWS › NEW TMDB ROW"
                    },
                    accent_rgb,
                ))
                .child(editorial_heading(if is_edit {
                    "Edit TMDB Row"
                } else {
                    "New TMDB Row"
                }))
                .into_any_element(),
        );

        // Live miniature shelf preview
        pane.push(
            div()
                .flex_none()
                .p(rems(1.0))
                .mb(rems(0.35))
                .rounded(rems(0.75))
                .bg(rgba(0xffffff08))
                .border_1()
                .border_color(rgba(0xffffff14))
                .flex()
                .flex_col()
                .gap(rems(0.65))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .gap(rems(0.75))
                        .child(
                            div()
                                .text_size(rems(1.5))
                                .line_height(rems(1.6))
                                .font_family(crate::theme::SERIF_FONT)
                                .text_color(rgb(0xf6f4f0))
                                .child(title_display.clone()),
                        )
                        .child(
                            div()
                                .text_size(rems(0.8125))
                                .text_color(rgb(0x9aa7ba))
                                .child(summary),
                        ),
                )
                .child(if preview_items.is_empty() {
                    div()
                        .py(rems(0.65))
                        .text_size(rems(0.875))
                        .text_color(rgb(0x9aa7ba))
                        .child("No sample titles match these filters.")
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .gap(rems(0.65))
                        .children(preview_items.into_iter().take(4).map(|item| {
                            div()
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .h(px(88.0))
                                .rounded(rems(0.5))
                                .overflow_hidden()
                                .border_1()
                                .border_color(rgba(0xffffff1f))
                                .bg(linear_gradient(
                                    135.0,
                                    linear_color_stop(rgb(item.color_a), 0.0),
                                    linear_color_stop(rgb(item.color_b), 1.0),
                                ))
                                .child(div().absolute().inset_0().bg(linear_gradient(
                                    180.0,
                                    linear_color_stop(rgba(0x0a0d1300), 0.3),
                                    linear_color_stop(rgba(0x0a0d13e6), 1.0),
                                )))
                                .child(
                                    div()
                                        .absolute()
                                        .bottom(rems(0.4))
                                        .left(rems(0.55))
                                        .right(rems(0.45))
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_size(rems(0.75))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(0xf6f4f0))
                                                .child(item.title),
                                        )
                                        .child(
                                            div()
                                                .text_size(rems(0.65))
                                                .text_color(rgb(0xc8d2e0))
                                                .child(format!(
                                                    "{} · ★ {:.1}",
                                                    item.year, item.rating
                                                )),
                                        ),
                                )
                        }))
                        .into_any_element()
                })
                .into_any_element(),
        );

        // Children 2..N: Field rows
        for field in fields {
            let target = SettingsTarget::TmdbField(field);
            let focused = right_focused && self.settings.focus_target == target;
            let label = tmdb_field_label(field, is_edit);
            let subtitle = tmdb_field_subtitle(field, draft);
            let val = tmdb_field_value(field, draft);

            let right_el: AnyElement = match field {
                TmdbEditorField::Title => div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(rems(0.5))
                    .child(
                        div()
                            .text_size(rems(0.9375))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xf6f4f0))
                            .child(title_display.clone()),
                    )
                    .child(
                        div()
                            .text_size(rems(1.125))
                            .text_color(rgb(0x9aa7ba))
                            .child("›"),
                    )
                    .into_any_element(),
                TmdbEditorField::Genres | TmdbEditorField::WatchProviders => {
                    let active = val != "Any";
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(rems(0.55))
                        .child(status_pill(&val, active, accent_rgb))
                        .child(
                            div()
                                .text_size(rems(1.125))
                                .text_color(rgb(0x9aa7ba))
                                .child("›"),
                        )
                        .into_any_element()
                }
                TmdbEditorField::Save => status_pill("Save", true, accent_rgb).into_any_element(),
                TmdbEditorField::Cancel => div()
                    .text_size(rems(0.875))
                    .text_color(rgb(0x9aa7ba))
                    .child("Back")
                    .into_any_element(),
                _ => cycler_pill(&val, focused).into_any_element(),
            };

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
                                .child(label),
                        )
                        .when_some(subtitle, |col, sub| {
                            col.child(
                                div()
                                    .text_size(rems(0.85))
                                    .text_color(rgb(0x9aa7ba))
                                    .child(sub),
                            )
                        }),
                )
                .child(right_el);

            pane.push_target(
                SettingsTarget::TmdbField(field),
                modal_button(
                    format!("sr-tmdb:{field:?}"),
                    focused,
                    row,
                    cx,
                    move |home, window, cx| {
                        home.home_rows_activate_target(
                            &SettingsTarget::TmdbField(field),
                            window,
                            cx,
                        );
                    },
                )
                .into_any_element(),
            );
        }

        pane.finish()
    }
}

fn tmdb_field_label(field: TmdbEditorField, is_edit: bool) -> &'static str {
    match field {
        TmdbEditorField::Title => "Row Title",
        TmdbEditorField::Preset => "Feed Preset",
        TmdbEditorField::MediaType => "Media Type",
        TmdbEditorField::SortOrder => "Sort Order",
        TmdbEditorField::Genres => "Genres",
        TmdbEditorField::YearMin => "From Year",
        TmdbEditorField::YearMax => "To Year",
        TmdbEditorField::MinRating => "Minimum Rating",
        TmdbEditorField::MinVotes => "Minimum Votes",
        TmdbEditorField::WatchProviders => "Streaming Providers",
        TmdbEditorField::Region => "Region",
        TmdbEditorField::Limit => "Item Limit",
        TmdbEditorField::Save => {
            if is_edit {
                "Save Changes"
            } else {
                "Add Row to Home"
            }
        }
        TmdbEditorField::Cancel => "Cancel",
    }
}

fn tmdb_field_subtitle(field: TmdbEditorField, draft: &TmdbDraft) -> Option<&'static str> {
    match field {
        TmdbEditorField::Title => Some(if draft.custom_title.is_some() {
            "Custom title"
        } else {
            "Auto-generated from filters"
        }),
        TmdbEditorField::Preset => Some("TMDB endpoint"),
        TmdbEditorField::MediaType => Some("Movies, TV series, or mixed"),
        TmdbEditorField::Region => Some("Applies to release & availability filtering"),
        _ => None,
    }
}

fn tmdb_field_value(field: TmdbEditorField, draft: &TmdbDraft) -> String {
    match field {
        TmdbEditorField::Title => draft.title(),
        TmdbEditorField::Preset => match draft.spec.preset {
            TmdbPreset::Trending => "Trending".into(),
            TmdbPreset::Popular => "Popular".into(),
            TmdbPreset::TopRated => "Top Rated".into(),
            TmdbPreset::Upcoming => "Upcoming".into(),
            TmdbPreset::Discover => "Discover".into(),
        },
        TmdbEditorField::MediaType => match draft.spec.media_type {
            TmdbMediaType::Movie => "Movies".into(),
            TmdbMediaType::Tv => "TV".into(),
            TmdbMediaType::Mixed => "Movies & TV".into(),
        },
        TmdbEditorField::SortOrder => match draft.spec.sort_order {
            TmdbSortOrder::PopularityDesc => "Popularity".into(),
            TmdbSortOrder::VoteAverageDesc => "Rating".into(),
            TmdbSortOrder::ReleaseDateDesc => "Release Date".into(),
            TmdbSortOrder::RevenueDesc => "Box Office".into(),
        },
        TmdbEditorField::Genres => {
            if draft.spec.genres.is_empty() {
                "Any".into()
            } else {
                let options = tmdb_genres_for_media_type(draft.spec.media_type);
                let names: Vec<_> = draft
                    .spec
                    .genres
                    .iter()
                    .filter_map(|id| options.iter().find(|o| o.id == *id).map(|o| o.label))
                    .collect();
                if names.len() <= 2 {
                    names.join(", ")
                } else {
                    format!("{} selected", names.len())
                }
            }
        }
        TmdbEditorField::YearMin => draft
            .spec
            .year_min
            .map_or_else(|| "Any".into(), |y| y.to_string()),
        TmdbEditorField::YearMax => draft
            .spec
            .year_max
            .map_or_else(|| "Any".into(), |y| y.to_string()),
        TmdbEditorField::MinRating => draft
            .spec
            .min_rating
            .map_or_else(|| "Any".into(), |r| format!("★ {r:.1}+")),
        TmdbEditorField::MinVotes => draft
            .spec
            .min_votes
            .map_or_else(|| "Any".into(), |v| format!("{v}+")),
        TmdbEditorField::WatchProviders => {
            if draft.spec.watch_providers.is_empty() {
                "Any".into()
            } else {
                let names: Vec<_> = draft
                    .spec
                    .watch_providers
                    .iter()
                    .filter_map(|id| {
                        TMDB_WATCH_PROVIDERS
                            .iter()
                            .find(|o| o.id == *id)
                            .map(|o| o.label)
                    })
                    .collect();
                if names.len() <= 2 {
                    names.join(", ")
                } else {
                    format!("{} selected", names.len())
                }
            }
        }
        TmdbEditorField::Region => draft.spec.region.clone().unwrap_or_else(|| "Auto".into()),
        TmdbEditorField::Limit => format!("{} items", draft.spec.limit),
        TmdbEditorField::Save | TmdbEditorField::Cancel => String::new(),
    }
}

fn cycle_slice<T: PartialEq + Clone>(options: &[T], current: &T, forward: bool) -> T {
    let idx = options.iter().position(|item| item == current).unwrap_or(0);
    let next = if forward {
        (idx + 1) % options.len()
    } else {
        (idx + options.len() - 1) % options.len()
    };
    options[next].clone()
}

/// Canonical sample titles shared with the Linux demo fixtures (`demo.rs`):
/// one table describing the seven sample movies/shows used across the UI.
pub(crate) struct PreviewSample {
    // Only the Linux demo fixtures consume the TMDB id and overview text.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub(crate) tmdb_id: u64,
    pub(crate) title: &'static str,
    pub(crate) media_type: TmdbMediaType,
    pub(crate) year: u16,
    pub(crate) rating: f32,
    pub(crate) votes: u32,
    pub(crate) genre_ids: &'static [u32],
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub(crate) overview: &'static str,
    pub(crate) color_a: u32,
    pub(crate) color_b: u32,
}

pub(crate) const PREVIEW_SAMPLES: &[PreviewSample] = &[
    PreviewSample {
        tmdb_id: 693134,
        title: "Dune: Part Two",
        overview: "Paul Atreides unites with Chani and the Fremen while seeking revenge against the conspirators who destroyed his family.",
        media_type: TmdbMediaType::Movie,
        year: 2024,
        rating: 8.2,
        votes: 4800,
        genre_ids: &[878, 12, 18],
        color_a: 0x6e3a12,
        color_b: 0xc97d2a,
    },
    PreviewSample {
        tmdb_id: 335984,
        title: "Blade Runner 2049",
        overview: "A young blade runner's discovery of a long-buried secret leads him to track down former blade runner Rick Deckard.",
        media_type: TmdbMediaType::Movie,
        year: 2017,
        rating: 7.9,
        votes: 13200,
        genre_ids: &[878, 9648, 18],
        color_a: 0x124c66,
        color_b: 0x2898b2,
    },
    PreviewSample {
        tmdb_id: 872585,
        title: "Oppenheimer",
        overview: "The story of J. Robert Oppenheimer's role in the development of the atomic bomb during World War II.",
        media_type: TmdbMediaType::Movie,
        year: 2023,
        rating: 8.1,
        votes: 8900,
        genre_ids: &[18, 36],
        color_a: 0x882616,
        color_b: 0xd66224,
    },
    PreviewSample {
        tmdb_id: 157336,
        title: "Interstellar",
        overview: "A team of explorers travels through a wormhole in space in an attempt to ensure humanity's survival.",
        media_type: TmdbMediaType::Movie,
        year: 2014,
        rating: 8.4,
        votes: 34500,
        genre_ids: &[12, 18, 878],
        color_a: 0x142c60,
        color_b: 0x4476ba,
    },
    PreviewSample {
        tmdb_id: 126308,
        title: "Shōgun",
        overview: "In Japan in the year 1600, Lord Yoshii Toranaga fights for his life as his enemies on the Council of Regents unite against him.",
        media_type: TmdbMediaType::Tv,
        year: 2024,
        rating: 8.5,
        votes: 2100,
        genre_ids: &[18, 10768],
        color_a: 0x701822,
        color_b: 0xb03834,
    },
    PreviewSample {
        tmdb_id: 94997,
        title: "Pluto",
        overview: "When the world's seven most advanced robots and their human allies are murdered one by one, Inspector Gesicht discovers he is also in danger.",
        media_type: TmdbMediaType::Tv,
        year: 2023,
        rating: 8.1,
        votes: 620,
        genre_ids: &[16, 10765, 9648],
        color_a: 0x165448,
        color_b: 0x34a286,
    },
    PreviewSample {
        tmdb_id: 95396,
        title: "Dark Matter",
        overview: "A physicist is abducted into an alternate version of his life and must navigate a labyrinth of realities to return home.",
        media_type: TmdbMediaType::Tv,
        year: 2024,
        rating: 7.8,
        votes: 540,
        genre_ids: &[10765, 18],
        color_a: 0x38206c,
        color_b: 0x7448bc,
    },
];

fn tmdb_preview_samples(spec: &TmdbRowSpec) -> Vec<&'static PreviewSample> {
    let mut items: Vec<&PreviewSample> = PREVIEW_SAMPLES
        .iter()
        .filter(|item| match spec.media_type {
            TmdbMediaType::Movie => item.media_type == TmdbMediaType::Movie,
            TmdbMediaType::Tv => item.media_type == TmdbMediaType::Tv,
            TmdbMediaType::Mixed => true,
        })
        .collect();
    if spec.preset == TmdbPreset::Discover {
        items.retain(|item| {
            let genre_ok =
                spec.genres.is_empty() || spec.genres.iter().any(|g| item.genre_ids.contains(g));
            let min_y_ok = spec.year_min.is_none_or(|y| item.year >= y);
            let max_y_ok = spec.year_max.is_none_or(|y| item.year <= y);
            let rating_ok = spec.min_rating.is_none_or(|r| item.rating >= r);
            let votes_ok = spec.min_votes.is_none_or(|v| item.votes >= v);
            genre_ok && min_y_ok && max_y_ok && rating_ok && votes_ok
        });
        match spec.sort_order {
            TmdbSortOrder::VoteAverageDesc => {
                items.sort_by(|a, b| b.rating.total_cmp(&a.rating));
            }
            TmdbSortOrder::ReleaseDateDesc => {
                items.sort_by_key(|item| std::cmp::Reverse(item.year));
            }
            _ => {}
        }
    }
    items
}

#[cfg(test)]
mod tmdb_picker_tests {
    use std::borrow::Cow;

    use gpui::AppContext as _;

    use screenroom_core::settings::{
        SettingsModal, SettingsSection, SettingsSubView, SettingsTarget, TmdbEditorField,
    };

    use super::tmdb_genres_for_media_type;
    use crate::Home;

    /// Boots a headless `Home` window the way `open_home` does, so modal state
    /// and key dispatch behave like the real fixture. Returns the view plus a
    /// visual test context bound to the caller's `TestAppContext`.
    fn launch_home(
        cx: &mut gpui::TestAppContext,
    ) -> (gpui::Entity<Home>, &mut gpui::VisualTestContext) {
        cx.update(|app| {
            gpui_kit::init(app);
            crate::Theme::change(crate::ThemeMode::Dark, None, app);
            let manrope: &[&[u8]] = &[
                include_bytes!("../assets/manrope-400.ttf"),
                include_bytes!("../assets/manrope-500.ttf"),
                include_bytes!("../assets/manrope-600.ttf"),
                include_bytes!("../assets/manrope-700.ttf"),
            ];
            let _ = app
                .text_system()
                .add_fonts(manrope.iter().copied().map(Cow::Borrowed).collect());
            let _ = app
                .text_system()
                .add_fonts(vec![Cow::Borrowed(include_bytes!(
                    "../assets/instrument_serif.ttf"
                ))]);
        });
        let (home, cx) = cx.add_window_view(Home::new);
        // open_home focuses the root focus handle after building the view;
        // key dispatch needs it focused.
        let focus = cx.update_entity(&home, |home, _| home.keyboard_focus.clone());
        cx.update(|window, app| focus.focus(window, app));
        (home, cx)
    }

    /// Opens Settings → Home Rows → the New TMDB Row editor, then the genre
    /// picker modal — the same flow as the TV report.
    fn open_genre_picker(cx: &mut gpui::VisualTestContext, home: &gpui::Entity<Home>) {
        home.update_in(cx, |home, window, cx| {
            home.open_settings(SettingsSection::HomeRows, true, cx);
            home.home_rows_activate_target(&SettingsTarget::AddTmdb, window, cx);
            assert!(
                matches!(
                    home.settings.sub_view,
                    Some(SettingsSubView::TmdbEditor { .. })
                ),
                "TMDB editor should be open"
            );
            home.home_rows_activate_target(
                &SettingsTarget::TmdbField(TmdbEditorField::Genres),
                window,
                cx,
            );
            assert!(
                matches!(home.settings.modal, Some(SettingsModal::TmdbPicker { .. })),
                "genre picker modal should be open"
            );
        });
    }

    /// TV report: with the genre picker open, OK on a genre pill toggles that
    /// pill, OK on "Done" closes the picker, and Back dismisses only the
    /// picker (the TMDB editor stays open).
    #[gpui::test]
    fn picker_responds_to_remote_ok_and_back(cx: &mut gpui::TestAppContext) {
        let (home, cx) = launch_home(cx);
        cx.update(|window, app| window.draw(app).clear(app));
        open_genre_picker(cx, &home);
        cx.update(|window, app| window.draw(app).clear(app));

        // Move to the second pill and press OK.
        cx.simulate_keystrokes("down enter");
        let (selected, genres, media_type) = cx.update_entity(&home, |home, _| {
            let selected = match home.settings.modal {
                Some(SettingsModal::TmdbPicker { selected, .. }) => selected,
                _ => panic!("genre picker should still be open"),
            };
            let genres = match &home.settings.sub_view {
                Some(SettingsSubView::TmdbEditor { draft, .. }) => draft.spec.genres.clone(),
                _ => panic!("TMDB editor should still be open"),
            };
            let media_type = match &home.settings.sub_view {
                Some(SettingsSubView::TmdbEditor { draft, .. }) => draft.spec.media_type,
                _ => unreachable!(),
            };
            (selected, genres, media_type)
        });
        let expected = tmdb_genres_for_media_type(media_type)[1].id;
        assert_eq!(selected, 1, "OK must not reset the picker selection");
        assert_eq!(genres, vec![expected], "OK must toggle the focused pill");

        // OK on "Done" closes the picker and keeps the editor open.
        cx.update_entity(&home, |home, _| {
            let count = match &home.settings.sub_view {
                Some(SettingsSubView::TmdbEditor { draft, .. }) => {
                    tmdb_genres_for_media_type(draft.spec.media_type).len()
                }
                _ => panic!("TMDB editor should still be open"),
            };
            if let Some(SettingsModal::TmdbPicker { selected, .. }) = home.settings.modal.as_mut() {
                *selected = count + 1; // index of the Done button
            }
        });
        cx.simulate_keystrokes("enter");
        let picker_state = cx.update_entity(&home, |home, _| {
            (
                home.settings.modal.is_some(),
                home.settings.sub_view.is_some(),
            )
        });
        assert!(!picker_state.0, "OK on Done must close the picker");
        assert!(picker_state.1, "Done must keep the TMDB editor open");

        // Back dismisses only the picker, not the whole editor.
        open_genre_picker(cx, &home);
        cx.simulate_keystrokes("escape");
        let back_state = cx.update_entity(&home, |home, _| {
            (
                home.settings.modal.is_some(),
                home.settings.sub_view.is_some(),
            )
        });
        assert!(!back_state.0, "Back must dismiss the picker");
        assert!(back_state.1, "Back must keep the TMDB editor open");
    }
}
