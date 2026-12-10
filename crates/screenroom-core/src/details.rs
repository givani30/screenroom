//! Presentation rules and playback provider matching for catalog titles
//! shared by the desktop and TV views.

use crate::launcher::TvApp;
use crate::providers::matching_provider_apps;

/// Formats a runtime for a movie or a series.
pub fn runtime_label(minutes: u16, last_episode: bool, series: bool) -> String {
    if last_episode {
        format!("{minutes} min (latest episode)")
    } else if series {
        format!("{minutes} min per episode")
    } else if minutes < 60 {
        format!("{minutes} min")
    } else if minutes.is_multiple_of(60) {
        format!("{}h", minutes / 60)
    } else {
        format!("{}h {}m", minutes / 60, minutes % 60)
    }
}

/// Builds the single metadata line shown under a title.
pub fn metadata_line(
    year: Option<u16>,
    runtime: Option<(u16, bool)>,
    series: bool,
    genres: &[String],
    rating: Option<f64>,
) -> String {
    let mut parts = Vec::new();
    if let Some(year) = year {
        parts.push(year.to_string());
    }
    if let Some((minutes, last_episode)) = runtime {
        parts.push(runtime_label(minutes, last_episode, series));
    }
    let genres = genres
        .iter()
        .take(3)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if !genres.is_empty() {
        parts.push(genres);
    }
    if let Some(rating) = rating {
        parts.push(format!("TMDB {rating:.1}/10"));
    }
    parts.join("  ·  ")
}

/// Builds a cleaner editorial metadata line for the redesigned Details view
/// (uses `★ 8.2` instead of `TMDB 8.2/10` and includes season counts for series).
pub fn editorial_metadata_line(
    year: Option<u16>,
    runtime: Option<(u16, bool)>,
    seasons: Option<u16>,
    series: bool,
    genres: &[String],
    rating: Option<f64>,
) -> String {
    let mut parts = Vec::new();
    if let Some(year) = year {
        parts.push(year.to_string());
    }
    if series && let Some(count) = seasons.filter(|&n| n > 0) {
        parts.push(if count == 1 {
            "1 Season".to_owned()
        } else {
            format!("{count} Seasons")
        });
    }
    if let Some((minutes, last_episode)) = runtime {
        parts.push(runtime_label(minutes, last_episode, series));
    }
    let genres = genres
        .iter()
        .take(3)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if !genres.is_empty() {
        parts.push(genres);
    }
    if let Some(rating) = rating {
        parts.push(format!("★ {rating:.1}"));
    }
    parts.join("   ·   ")
}

/// Returns individual editorial metadata parts in wrap-friendly order
/// (`year`, `★ rating`, `seasons`, `runtime`, `genres`) so ratings never orphan.
pub fn editorial_metadata_parts(
    year: Option<u16>,
    runtime: Option<(u16, bool)>,
    seasons: Option<u16>,
    series: bool,
    genres: &[String],
    rating: Option<f64>,
) -> Vec<String> {
    let mut parts = Vec::new();
    if let Some(year) = year {
        parts.push(year.to_string());
    }
    if let Some(rating) = rating {
        parts.push(format!("★ {rating:.1}"));
    }
    if series && let Some(count) = seasons.filter(|&n| n > 0) {
        parts.push(if count == 1 {
            "1 Season".to_owned()
        } else {
            format!("{count} Seasons")
        });
    }
    if let Some((minutes, last_episode)) = runtime {
        parts.push(runtime_label(minutes, last_episode, series));
    }
    let genres = genres
        .iter()
        .take(3)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if !genres.is_empty() {
        parts.push(genres);
    }
    parts
}

/// Strips control/format characters and collapses Unicode whitespace into single
/// ASCII spaces, returning `None` if nothing remains.
pub fn sanitize_editorial_text(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            if !out.is_empty() {
                pending_space = true;
            }
        } else if c.is_control() || matches!(c, '\u{200B}'..='\u{200F}' | '\u{FEFF}' | '\u{2060}') {
            continue;
        } else {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(c);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Matches TMDB streaming provider names against installed Android TV apps,
/// returning deduplicated `(display_name, package_id)` pairs in priority order.
pub fn match_installed_providers(
    provider_names: &[String],
    installed_apps: &[TvApp],
) -> Vec<(String, String)> {
    let mut matched = Vec::new();
    let mut seen_packages = std::collections::HashSet::new();

    for name in provider_names {
        let Some(candidates) = matching_provider_apps(name) else {
            continue;
        };
        for candidate in candidates {
            let (label, package) = (candidate.label, candidate.package);
            if installed_apps.iter().any(|app| app.id == package) && seen_packages.insert(package) {
                matched.push((label.to_owned(), package.to_owned()));
                break;
            }
        }
    }
    matched
}

/// Validates a YouTube video ID (`[A-Za-z0-9_-]{11}`).
pub fn is_valid_youtube_key(key: &str) -> bool {
    key.len() == 11
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// Preferred trailer playback apps in priority order.
pub const TRAILER_APPS: &[(&str, &str)] = &[
    ("SmartTube", "org.smarttube.stable"),
    ("SmartTube", "org.smarttube.beta"),
    ("YouTube", "com.google.android.youtube.tv"),
];

/// Returns the highest-priority installed trailer playback app `(label, package)`.
pub fn preferred_trailer_app(installed_apps: &[TvApp]) -> Option<(&'static str, &'static str)> {
    TRAILER_APPS
        .iter()
        .copied()
        .find(|(_, package)| installed_apps.iter().any(|app| app.id == *package))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtimes_follow_the_reference_labels() {
        assert_eq!(runtime_label(45, false, false), "45 min");
        assert_eq!(runtime_label(60, false, false), "1h");
        assert_eq!(runtime_label(125, false, false), "2h 5m");
        assert_eq!(runtime_label(50, false, true), "50 min per episode");
        assert_eq!(runtime_label(50, true, true), "50 min (latest episode)");
        assert_eq!(runtime_label(50, true, false), "50 min (latest episode)");
    }

    #[test]
    fn metadata_joins_present_parts_in_reference_order() {
        let genres = ["Drama".to_owned(), "Mystery".to_owned()];
        assert_eq!(
            metadata_line(Some(2024), Some((125, false)), false, &genres, Some(7.46)),
            "2024  ·  2h 5m  ·  Drama, Mystery  ·  TMDB 7.5/10"
        );
    }

    #[test]
    fn metadata_skips_missing_parts_and_limits_genres() {
        let genres = [
            "Drama".to_owned(),
            "Mystery".to_owned(),
            "Comedy".to_owned(),
            "Fantasy".to_owned(),
        ];
        assert_eq!(
            metadata_line(None, Some((48, false)), true, &genres, None),
            "48 min per episode  ·  Drama, Mystery, Comedy"
        );
        assert_eq!(metadata_line(None, None, true, &[], None), "");
    }

    #[test]
    fn editorial_metadata_formats_seasons_and_star_rating() {
        let genres = ["Sci-Fi".to_owned(), "Drama".to_owned()];
        assert_eq!(
            editorial_metadata_line(
                Some(2024),
                Some((52, false)),
                Some(2),
                true,
                &genres,
                Some(8.4)
            ),
            "2024   ·   2 Seasons   ·   52 min per episode   ·   Sci-Fi, Drama   ·   ★ 8.4"
        );
        assert_eq!(
            editorial_metadata_parts(
                Some(2024),
                Some((52, false)),
                Some(2),
                true,
                &genres,
                Some(8.4)
            ),
            vec![
                "2024",
                "★ 8.4",
                "2 Seasons",
                "52 min per episode",
                "Sci-Fi, Drama",
            ]
        );
    }

    #[test]
    fn sanitize_editorial_text_strips_control_chars_and_normalizes_whitespace() {
        assert_eq!(
            sanitize_editorial_text(
                "\u{3000}\t\u{200B}Detectives\u{00A0}from   the\npast.\u{FEFF}  "
            ),
            Some("Detectives from the past.".to_owned())
        );
        assert_eq!(sanitize_editorial_text(" \t\u{3000}\u{200B}\n "), None);
        assert_eq!(sanitize_editorial_text(""), None);
    }

    #[test]
    fn match_installed_providers_maps_and_deduplicates_installed_apps() {
        let apps = vec![
            TvApp {
                id: "com.netflix.ninja".into(),
                label: "Netflix".into(),
            },
            TvApp {
                id: "com.crunchyroll.crunchyroid".into(),
                label: "Crunchyroll".into(),
            },
            TvApp {
                id: "com.disney.disneyplus".into(),
                label: "Disney+".into(),
            },
            TvApp {
                id: "com.apple.atve.androidtv.appletv".into(),
                label: "Apple TV".into(),
            },
            TvApp {
                id: "com.wbd.stream".into(),
                label: "Max".into(),
            },
            TvApp {
                id: "com.plexapp.android".into(),
                label: "Plex".into(),
            },
        ];
        let providers = vec![
            "Netflix".into(),
            "Netflix Standard with Ads".into(),
            "Disney Plus".into(),
            "Apple TV".into(),
            "HBO Max".into(),
            "Plex".into(),
            "Crunchyroll Amazon Channel".into(),
        ];
        assert_eq!(
            match_installed_providers(&providers, &apps),
            vec![
                ("Netflix".to_owned(), "com.netflix.ninja".to_owned()),
                ("Disney+".to_owned(), "com.disney.disneyplus".to_owned()),
                (
                    "Apple TV".to_owned(),
                    "com.apple.atve.androidtv.appletv".to_owned(),
                ),
                ("Max".to_owned(), "com.wbd.stream".to_owned()),
                ("Plex".to_owned(), "com.plexapp.android".to_owned()),
                (
                    "Crunchyroll".to_owned(),
                    "com.crunchyroll.crunchyroid".to_owned(),
                ),
            ]
        );
    }

    #[test]
    fn youtube_key_validation_and_trailer_app_priority() {
        assert!(is_valid_youtube_key("Way9Dexny3w"));
        assert!(is_valid_youtube_key("6W1d_5N2p8w"));
        assert!(!is_valid_youtube_key("too_short"));
        assert!(!is_valid_youtube_key("bad/char!12"));

        let youtube_only = vec![TvApp {
            id: "com.google.android.youtube.tv".into(),
            label: "YouTube".into(),
        }];
        assert_eq!(
            preferred_trailer_app(&youtube_only),
            Some(("YouTube", "com.google.android.youtube.tv"))
        );

        let with_smarttube = vec![
            TvApp {
                id: "com.google.android.youtube.tv".into(),
                label: "YouTube".into(),
            },
            TvApp {
                id: "org.smarttube.stable".into(),
                label: "SmartTube".into(),
            },
        ];
        assert_eq!(
            preferred_trailer_app(&with_smarttube),
            Some(("SmartTube", "org.smarttube.stable"))
        );
        assert_eq!(preferred_trailer_app(&[]), None);
    }
}
