use gpui::ImageFormat;
use screenroom_core::color::AmbientPalette;

pub const DEFAULT_WALLPAPER_ID: &str = "earth";
pub const SETS: &[(&str, &str)] = &[
    ("earth", "Earth"),
    ("alpine", "Alpine"),
    ("oceanic", "Oceanic"),
    ("flow", "Flow"),
    ("cosmos", "Cosmos"),
    ("monolith", "Monolith"),
];

/// Old preferences contain individual image IDs. Keep them mapped to their set.
pub fn set(id: &str) -> (&'static str, &'static str) {
    SETS.iter()
        .copied()
        .find(|(key, name)| {
            *key == id
                || PRESETS
                    .iter()
                    .any(|image| image.id == id && image.set == *name)
        })
        .unwrap_or(SETS[0])
}

pub fn image_for_set(id: &str, rotation: u64) -> &'static WallpaperPreset {
    let (_, name) = set(id);
    let count = PRESETS.iter().filter(|image| image.set == name).count();
    PRESETS
        .iter()
        .filter(|image| image.set == name)
        .nth((rotation % count as u64) as usize)
        .unwrap_or_else(default_preset)
}

pub fn current_rotation() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 300
}

#[derive(Clone, Copy, Debug)]
pub struct WallpaperPreset {
    pub id: &'static str,
    pub set: &'static str,
    pub name: &'static str,
    pub format: ImageFormat,
    pub asset_path: &'static str,
    pub palette: AmbientPalette,
    pub credit: &'static str,
}

pub fn load_bytes(preset: &WallpaperPreset) -> Option<Vec<u8>> {
    #[cfg(target_os = "android")]
    {
        crate::android::load_asset_bytes(preset.asset_path)
    }
    #[cfg(not(target_os = "android"))]
    {
        let manifest_relative = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../screenroom/app/src/main/assets")
            .join(preset.asset_path);
        std::fs::read(&manifest_relative).ok().or_else(|| {
            std::fs::read(
                std::path::Path::new("screenroom/app/src/main/assets").join(preset.asset_path),
            )
            .ok()
        })
    }
}

pub const PRESETS: &[WallpaperPreset] = &[
    WallpaperPreset {
        id: "earth",
        set: "Earth",
        name: "Earth",
        format: ImageFormat::Jpeg,
        asset_path: "wallpapers/earth/backdrop.jpg",
        palette: AmbientPalette {
            accent: [0.48, 0.66, 0.86],
            glow_tint: [0.07, 0.12, 0.21],
            shadow: [0.02, 0.04, 0.08],
        },
        credit: "Earth — Unsplash License",
    },
    WallpaperPreset {
        id: "alpine-mist",
        set: "Alpine",
        name: "Mist Dawn",
        format: ImageFormat::Webp,
        asset_path: "wallpapers/alpine/jv0YIBDYfr0.webp",
        palette: AmbientPalette {
            accent: [0.56, 0.66, 0.78],
            glow_tint: [0.08, 0.11, 0.16],
            shadow: [0.025, 0.035, 0.055],
        },
        credit: "Alpine · Mist Dawn — Caroline Badran (Unsplash: jv0YIBDYfr0)",
    },
    WallpaperPreset {
        id: "alpine-peaks",
        set: "Alpine",
        name: "Dark Peaks",
        format: ImageFormat::Webp,
        asset_path: "wallpapers/alpine/N47Pk5QhRfw.webp",
        palette: AmbientPalette {
            accent: [0.54, 0.63, 0.74],
            glow_tint: [0.075, 0.10, 0.145],
            shadow: [0.025, 0.035, 0.05],
        },
        credit: "Alpine · Dark Peaks — Viktoriia Ananeva (Unsplash: N47Pk5QhRfw)",
    },
    WallpaperPreset {
        id: "alpine-ridge",
        set: "Alpine",
        name: "Shadow Ridge",
        format: ImageFormat::Webp,
        asset_path: "wallpapers/alpine/NY0ymGLl-rs.webp",
        palette: AmbientPalette {
            accent: [0.55, 0.64, 0.76],
            glow_tint: [0.075, 0.105, 0.155],
            shadow: [0.025, 0.035, 0.055],
        },
        credit: "Alpine · Shadow Ridge — Unsplash (NY0ymGLl-rs)",
    },
    WallpaperPreset {
        id: "oceanic-waves",
        set: "Oceanic",
        name: "Deep Waves",
        format: ImageFormat::Webp,
        asset_path: "wallpapers/oceanic/k1EeT-7RA1g.webp",
        palette: AmbientPalette {
            accent: [0.46, 0.68, 0.86],
            glow_tint: [0.065, 0.115, 0.195],
            shadow: [0.02, 0.04, 0.075],
        },
        credit: "Oceanic · Deep Waves — Kristaps Ungurs (Unsplash: k1EeT-7RA1g)",
    },
    WallpaperPreset {
        id: "oceanic-aerial",
        set: "Oceanic",
        name: "Tidal Aerial",
        format: ImageFormat::Webp,
        asset_path: "wallpapers/oceanic/Vm6mxpQHh30.webp",
        palette: AmbientPalette {
            accent: [0.44, 0.70, 0.82],
            glow_tint: [0.06, 0.12, 0.18],
            shadow: [0.02, 0.045, 0.07],
        },
        credit: "Oceanic · Tidal Aerial — Alex Varela (Unsplash: Vm6mxpQHh30)",
    },
    WallpaperPreset {
        id: "flow-smoke",
        set: "Flow",
        name: "Blue Smoke",
        format: ImageFormat::Webp,
        asset_path: "wallpapers/flow/egWTpKFu8rU.webp",
        palette: AmbientPalette {
            accent: [0.46, 0.66, 0.90],
            glow_tint: [0.065, 0.115, 0.215],
            shadow: [0.02, 0.04, 0.085],
        },
        credit: "Flow · Blue Smoke — Simon Lee (Unsplash: egWTpKFu8rU)",
    },
    WallpaperPreset {
        id: "flow-curve",
        set: "Flow",
        name: "Aqua Curve",
        format: ImageFormat::Webp,
        asset_path: "wallpapers/flow/AY4b6FF1blE.webp",
        palette: AmbientPalette {
            accent: [0.42, 0.72, 0.84],
            glow_tint: [0.06, 0.125, 0.185],
            shadow: [0.02, 0.045, 0.07],
        },
        credit: "Flow · Aqua Curve — Unsplash (AY4b6FF1blE)",
    },
    WallpaperPreset {
        id: "flow-gradient",
        set: "Flow",
        name: "Deep Gradient",
        format: ImageFormat::Webp,
        asset_path: "wallpapers/flow/OzfD79w8ptA.webp",
        palette: AmbientPalette {
            accent: [0.48, 0.64, 0.88],
            glow_tint: [0.07, 0.11, 0.205],
            shadow: [0.02, 0.035, 0.08],
        },
        credit: "Flow · Deep Gradient — Codioful (Unsplash: OzfD79w8ptA)",
    },
    WallpaperPreset {
        id: "flow-waves",
        set: "Flow",
        name: "Violet Waves",
        format: ImageFormat::Webp,
        asset_path: "wallpapers/flow/dYksH3vHorc.webp",
        palette: AmbientPalette {
            accent: [0.62, 0.56, 0.88],
            glow_tint: [0.105, 0.09, 0.205],
            shadow: [0.035, 0.03, 0.08],
        },
        credit: "Flow · Violet Waves — Unsplash (dYksH3vHorc)",
    },
    WallpaperPreset {
        id: "cosmos-trails",
        set: "Cosmos",
        name: "Star Trails",
        format: ImageFormat::Webp,
        asset_path: "wallpapers/cosmos/nmQOnHhMl1Q.webp",
        palette: AmbientPalette {
            accent: [0.54, 0.64, 0.84],
            glow_tint: [0.08, 0.105, 0.185],
            shadow: [0.025, 0.035, 0.07],
        },
        credit: "Cosmos · Star Trails — Josh Williams (Unsplash: nmQOnHhMl1Q)",
    },
    WallpaperPreset {
        id: "monolith-concrete",
        set: "Monolith",
        name: "Brutalist Sky",
        format: ImageFormat::Webp,
        asset_path: "wallpapers/monolith/kHG5d5g8Dvo.webp",
        palette: AmbientPalette::neutral(),
        credit: "Monolith · Brutalist Sky — Aram Ramazyan (Unsplash: kHG5d5g8Dvo)",
    },
];

pub fn default_preset() -> &'static WallpaperPreset {
    &PRESETS[0]
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_WALLPAPER_ID, PRESETS, SETS, image_for_set, load_bytes, set};
    use std::collections::HashSet;

    #[test]
    fn preset_ids_are_unique_and_assets_exist() {
        let mut ids = HashSet::new();
        for item in PRESETS {
            assert!(!item.id.is_empty());
            assert!(!item.asset_path.is_empty());
            let bytes = load_bytes(item)
                .unwrap_or_else(|| panic!("missing wallpaper asset on disk: {}", item.asset_path));
            assert!(
                !bytes.is_empty(),
                "empty wallpaper asset: {}",
                item.asset_path
            );
            assert!(ids.insert(item.id), "duplicate wallpaper id: {}", item.id);
        }
        assert_eq!(set(DEFAULT_WALLPAPER_ID).0, DEFAULT_WALLPAPER_ID);
        assert_eq!(set("unknown-id").0, DEFAULT_WALLPAPER_ID);
    }

    #[test]
    fn sets_rotate_and_existing_image_preferences_migrate() {
        for (id, name) in SETS {
            let images: Vec<_> = PRESETS.iter().filter(|image| image.set == *name).collect();
            assert!(!images.is_empty());
            for (index, image) in images.iter().enumerate() {
                assert_eq!(set(image.id).0, *id);
                assert_eq!(image_for_set(id, index as u64).id, image.id);
                assert_eq!(image_for_set(image.id, index as u64).id, image.id);
            }
            assert_eq!(image_for_set(id, images.len() as u64).id, images[0].id);
        }
    }
}
