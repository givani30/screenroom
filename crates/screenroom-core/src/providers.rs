//! Shared Android TV provider and package registry.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProviderApp {
    pub label: &'static str,
    pub package: &'static str,
    pub watch_next: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ProviderMatch {
    pub name_fragment: &'static str,
    pub apps: &'static [ProviderApp],
}

const NETFLIX: &[ProviderApp] = &[ProviderApp {
    label: "Netflix",
    package: "com.netflix.ninja",
    watch_next: true,
}];
const PRIME: &[ProviderApp] = &[ProviderApp {
    label: "Prime Video",
    package: "com.amazon.amazonvideo.livingroom",
    watch_next: true,
}];
const CRUNCHYROLL: &[ProviderApp] = &[ProviderApp {
    label: "Crunchyroll",
    package: "com.crunchyroll.crunchyroid",
    watch_next: true,
}];
pub(crate) const YOUTUBE: &[ProviderApp] = &[
    ProviderApp {
        label: "SmartTube",
        package: "org.smarttube.stable",
        watch_next: true,
    },
    ProviderApp {
        label: "SmartTube",
        package: "org.smarttube.beta",
        watch_next: true,
    },
    ProviderApp {
        label: "YouTube",
        package: "com.google.android.youtube.tv",
        watch_next: true,
    },
];
const DISNEY: &[ProviderApp] = &[ProviderApp {
    label: "Disney+",
    package: "com.disney.disneyplus",
    watch_next: false,
}];
const APPLE_TV: &[ProviderApp] = &[ProviderApp {
    label: "Apple TV",
    package: "com.apple.atve.androidtv.appletv",
    watch_next: false,
}];
const MAX: &[ProviderApp] = &[
    ProviderApp {
        label: "Max",
        package: "com.wbd.stream",
        watch_next: false,
    },
    ProviderApp {
        label: "Max",
        package: "com.hbo.hbonow",
        watch_next: false,
    },
];
const PLEX: &[ProviderApp] = &[ProviderApp {
    label: "Plex",
    package: "com.plexapp.android",
    watch_next: false,
}];

pub const PROVIDER_MATCHES: &[ProviderMatch] = &[
    ProviderMatch {
        name_fragment: "netflix",
        apps: NETFLIX,
    },
    ProviderMatch {
        name_fragment: "crunchyroll",
        apps: CRUNCHYROLL,
    },
    ProviderMatch {
        name_fragment: "disney",
        apps: DISNEY,
    },
    ProviderMatch {
        name_fragment: "apple tv",
        apps: APPLE_TV,
    },
    ProviderMatch {
        name_fragment: "max",
        apps: MAX,
    },
    ProviderMatch {
        name_fragment: "hbo",
        apps: MAX,
    },
    ProviderMatch {
        name_fragment: "prime video",
        apps: PRIME,
    },
    ProviderMatch {
        name_fragment: "amazon",
        apps: PRIME,
    },
    ProviderMatch {
        name_fragment: "youtube",
        apps: YOUTUBE,
    },
    ProviderMatch {
        name_fragment: "plex",
        apps: PLEX,
    },
    ProviderMatch {
        name_fragment: "stremio",
        apps: STREMIO_APPS,
    },
    ProviderMatch {
        name_fragment: "jellyfin",
        apps: JELLYFIN_APPS,
    },
];

const STREMIO_APPS: &[ProviderApp] = &[ProviderApp {
    label: "Stremio",
    package: "com.stremio.one",
    watch_next: true,
}];
const JELLYFIN_APPS: &[ProviderApp] = &[ProviderApp {
    label: "Jellyfin",
    package: "org.jellyfin.androidtv",
    watch_next: true,
}];

pub fn watch_next_publisher(package: &str) -> Option<&'static str> {
    PROVIDER_MATCHES
        .iter()
        .flat_map(|entry| entry.apps)
        .find(|app| app.watch_next && app.package == package)
        .map(|app| app.label)
}

/// Returns the known display label for any provider package in the registry.
pub fn known_publisher(package: &str) -> Option<&'static str> {
    PROVIDER_MATCHES
        .iter()
        .flat_map(|entry| entry.apps)
        .find(|app| app.package == package)
        .map(|app| app.label)
}

/// Returns a display label for any Android TV package, falling back to a
/// humanized segment from the reverse-DNS package identifier.
pub fn publisher_label(package: &str) -> String {
    if let Some(label) = known_publisher(package) {
        return label.to_owned();
    }
    const GENERIC: &[&str] = &[
        "com",
        "org",
        "net",
        "io",
        "tv",
        "android",
        "androidtv",
        "app",
        "mobile",
        "client",
        "one",
        "livingroom",
        "google",
    ];
    let candidate = package
        .split('.')
        .filter(|seg| !seg.is_empty())
        .rev()
        .find(|seg| !GENERIC.contains(&seg.to_ascii_lowercase().as_str()))
        .or_else(|| package.split('.').rfind(|seg| !seg.is_empty()));
    let Some(segment) = candidate else {
        return package.to_owned();
    };
    let mut chars = segment.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => package.to_owned(),
    }
}

/// Returns whether the package is one of the YouTube-like playback apps
/// (SmartTube variants or the official YouTube for TV app).
pub fn is_youtube_package(package: &str) -> bool {
    YOUTUBE.iter().any(|app| app.package == package)
}

pub fn matching_provider_apps(name: &str) -> Option<&'static [ProviderApp]> {
    let lower = name.to_ascii_lowercase();
    PROVIDER_MATCHES
        .iter()
        .find(|entry| lower.contains(entry.name_fragment))
        .map(|entry| entry.apps)
}

#[cfg(test)]
mod tests {
    use super::{PROVIDER_MATCHES, matching_provider_apps, watch_next_publisher};

    #[test]
    fn watch_next_allowlist_is_exact_and_provider_matches_are_shared() {
        let allowed = [
            "org.smarttube.stable",
            "org.smarttube.beta",
            "com.netflix.ninja",
            "com.amazon.amazonvideo.livingroom",
            "com.crunchyroll.crunchyroid",
            "com.stremio.one",
            "org.jellyfin.androidtv",
            "com.google.android.youtube.tv",
        ];
        for package in allowed {
            assert!(watch_next_publisher(package).is_some(), "{package}");
        }
        assert_eq!(watch_next_publisher("com.disney.disneyplus"), None);
        assert_eq!(watch_next_publisher("com.plexapp.android"), None);
        assert!(matching_provider_apps("Disney Plus").is_some());
        assert!(matching_provider_apps("Apple TV").is_some());
        assert!(matching_provider_apps("Plex").is_some());
        assert!(
            PROVIDER_MATCHES
                .iter()
                .flat_map(|entry| entry.apps)
                .any(|app| app.package == "com.wbd.stream")
        );
    }
}
