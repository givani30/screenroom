use gpui::ImageFormat;
use screenroom_core::color::AmbientPalette;

pub const DEFAULT_WALLPAPER_ID: &str = "earth";

#[derive(Clone, Copy, Debug)]
pub struct WallpaperPreset {
    pub id: &'static str,
    pub set: &'static str,
    pub name: &'static str,
    pub format: ImageFormat,
    pub bytes: &'static [u8],
    pub palette: AmbientPalette,
    pub credit: &'static str,
}

pub const PRESETS: &[WallpaperPreset] = &[
    WallpaperPreset {
        id: "earth",
        set: "Earth",
        name: "Earth",
        format: ImageFormat::Jpeg,
        bytes: include_bytes!("../../../screenroom/app/src/main/res/drawable-nodpi/backdrop.jpg"),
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
        bytes: include_bytes!("../assets/wallpapers/alpine/jv0YIBDYfr0.webp"),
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
        bytes: include_bytes!("../assets/wallpapers/alpine/N47Pk5QhRfw.webp"),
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
        bytes: include_bytes!("../assets/wallpapers/alpine/NY0ymGLl-rs.webp"),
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
        bytes: include_bytes!("../assets/wallpapers/oceanic/k1EeT-7RA1g.webp"),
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
        bytes: include_bytes!("../assets/wallpapers/oceanic/Vm6mxpQHh30.webp"),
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
        bytes: include_bytes!("../assets/wallpapers/flow/egWTpKFu8rU.webp"),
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
        bytes: include_bytes!("../assets/wallpapers/flow/AY4b6FF1blE.webp"),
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
        bytes: include_bytes!("../assets/wallpapers/flow/OzfD79w8ptA.webp"),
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
        bytes: include_bytes!("../assets/wallpapers/flow/dYksH3vHorc.webp"),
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
        bytes: include_bytes!("../assets/wallpapers/cosmos/nmQOnHhMl1Q.webp"),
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
        bytes: include_bytes!("../assets/wallpapers/monolith/kHG5d5g8Dvo.webp"),
        palette: AmbientPalette::neutral(),
        credit: "Monolith · Brutalist Sky — Aram Ramazyan (Unsplash: kHG5d5g8Dvo)",
    },
];

pub fn default_preset() -> &'static WallpaperPreset {
    &PRESETS[0]
}

pub fn preset(id: &str) -> &'static WallpaperPreset {
    PRESETS
        .iter()
        .find(|preset| preset.id == id)
        .unwrap_or_else(default_preset)
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_WALLPAPER_ID, PRESETS, preset};
    use std::collections::HashSet;

    #[test]
    fn preset_ids_are_unique_and_nonempty() {
        let mut ids = HashSet::new();
        for item in PRESETS {
            assert!(!item.id.is_empty());
            assert!(!item.bytes.is_empty());
            assert!(ids.insert(item.id), "duplicate wallpaper id: {}", item.id);
        }
        assert_eq!(preset(DEFAULT_WALLPAPER_ID).id, DEFAULT_WALLPAPER_ID);
        assert_eq!(preset("unknown-id").id, DEFAULT_WALLPAPER_ID);
    }
}
