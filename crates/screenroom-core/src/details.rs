//! Presentation rules for catalog titles shared by the desktop and TV views.
//!
//! These mirror the reference launcher so the same title reads identically on
//! both surfaces: `62 min`, `1h`, `1h 5m`, `48 min per episode`, or
//! `48 min (latest episode)`.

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
}
