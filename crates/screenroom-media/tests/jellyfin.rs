use reqwest::Url;
use screenroom_media::jellyfin::{ItemKind, Jellyfin, ResumeResponse};

#[test]
fn resume_filters_completed_items_and_uses_series_metadata() {
    let source: ResumeResponse =
        serde_json::from_str(include_str!("fixtures/jellyfin_resume.json")).unwrap();
    let items = source.resume_items(&Url::parse("https://media.example.test/jellyfin").unwrap());
    let [episode, movie] = items.as_slice() else {
        panic!("expected two active items")
    };
    assert_eq!(episode.title, "Sample Series · Episode One");
    assert_eq!(episode.art_title, "Sample Series");
    assert_eq!(episode.kind, Some(ItemKind::Tv));
    assert_eq!(episode.progress, 0.25);
    assert_eq!(episode.year, None);
    assert_eq!(episode.tmdb_id, None);
    assert_eq!(episode.imdb_id, None);
    assert_eq!(
        episode.hero_artwork[0].path(),
        "/jellyfin/Items/show/Images/Backdrop/0"
    );
    assert_eq!(
        episode.artwork.path(),
        "/jellyfin/Items/episode%2F1/Images/Primary"
    );
    assert!(episode.played_at_ms > movie.played_at_ms);
    assert_eq!(movie.year, Some(2020));
    assert_eq!(movie.tmdb_id, Some(222));
    assert_eq!(movie.imdb_id.as_deref(), Some("tt222"));
}

#[test]
fn server_addresses_cannot_embed_credentials_or_use_cleartext() {
    assert!(Jellyfin::new("http://server.example.test", "abc").is_err());
    assert!(Jellyfin::new("https://user:pass@server.example.test", "abc").is_err());
    assert!(Jellyfin::new("https://server.example.test/proxy", "abc").is_ok());
}
