//! Decode-time dominant color extraction for artwork-adaptive ambient lighting.
//!
//! Runs purely on CPU over decoded RGBA/BGRA image buffers (zero GPU readback)
//! and clamps colors into a tasteful cinema-dark palette so text contrast and
//! Screenroom's dark atmospheric identity are always preserved.

/// Extracted cinema-clamped ambient palette for a hero artwork.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmbientPalette {
    /// Subtle readable highlight accent for hero eyebrows and focused indicators.
    pub accent: [f32; 3],
    /// Deep atmospheric color blended softly into the backdrop edges.
    pub glow_tint: [f32; 3],
    /// Dark artwork-tinted color for the focused card's localized drop shadow.
    pub shadow: [f32; 3],
}

impl AmbientPalette {
    /// Default cool-slate palette used for monochrome artwork or neutral surfaces.
    pub const fn neutral() -> Self {
        Self {
            accent: [0.56, 0.66, 0.80],
            glow_tint: [0.075, 0.105, 0.165],
            shadow: [0.025, 0.04, 0.07],
        }
    }

    /// Packs an sRGB `[f32; 3]` into `0xRRGGBB`.
    pub fn to_rgb_u32(rgb: [f32; 3]) -> u32 {
        let r = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u32;
        let g = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u32;
        let b = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u32;
        (r << 16) | (g << 8) | b
    }

    /// Packs an sRGB `[f32; 3]` and alpha `0.0..=1.0` into `0xRRGGBBAA`.
    pub fn to_rgba_u32(rgb: [f32; 3], alpha: f32) -> u32 {
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
        (Self::to_rgb_u32(rgb) << 8) | a
    }
}

impl Default for AmbientPalette {
    fn default() -> Self {
        Self::neutral()
    }
}

/// Extracts an `AmbientPalette` from a tightly packed 4-byte-per-pixel BGRA buffer.
pub fn extract_ambient_bgra(pixels: &[u8], width: u32, height: u32) -> AmbientPalette {
    extract_ambient(pixels, width, height, true)
}

/// Extracts an `AmbientPalette` from a tightly packed 4-byte-per-pixel RGBA buffer.
pub fn extract_ambient_rgba(pixels: &[u8], width: u32, height: u32) -> AmbientPalette {
    extract_ambient(pixels, width, height, false)
}

fn extract_ambient(pixels: &[u8], width: u32, height: u32, is_bgra: bool) -> AmbientPalette {
    let pixel_count = (width as usize).saturating_mul(height as usize);
    if pixel_count == 0 || pixels.len() < pixel_count * 4 {
        return AmbientPalette::neutral();
    }

    const BUCKETS: usize = 16;
    let mut bucket_weight = [0.0f32; BUCKETS];
    let mut bucket_rgb = [[0.0f32; 3]; BUCKETS];

    // Sample a roughly uniform 2D grid. A linear stride can repeatedly land
    // on the same columns when the stride shares factors with the image width
    // (notably common 16:9 sizes such as 1024x576).
    let target_samples = 2048usize;
    let aspect = width as f64 / height as f64;
    let sample_cols =
        ((target_samples as f64 * aspect).sqrt().round() as usize).clamp(1, width as usize);
    let sample_rows = (target_samples / sample_cols).max(1).min(height as usize);
    for row in 0..sample_rows {
        let y = ((row * 2 + 1) * height as usize / (sample_rows * 2)).min(height as usize - 1);
        for col in 0..sample_cols {
            let x = ((col * 2 + 1) * width as usize / (sample_cols * 2)).min(width as usize - 1);
            let index = y * width as usize + x;
            let offset = index * 4;
            let a = pixels[offset + 3];
            if a >= 128 {
                let (r, g, b) = if is_bgra {
                    (
                        f32::from(pixels[offset + 2]) / 255.0,
                        f32::from(pixels[offset + 1]) / 255.0,
                        f32::from(pixels[offset]) / 255.0,
                    )
                } else {
                    (
                        f32::from(pixels[offset]) / 255.0,
                        f32::from(pixels[offset + 1]) / 255.0,
                        f32::from(pixels[offset + 2]) / 255.0,
                    )
                };
                let (h, s, l) = rgb_to_hsl(r, g, b);
                if s >= 0.14 && (0.10..=0.90).contains(&l) {
                    let mid_l = 1.0 - ((l - 0.48).abs() * 1.6).min(0.85);
                    let weight = s * mid_l;
                    let bucket = ((h * BUCKETS as f32).floor() as usize).min(BUCKETS - 1);
                    bucket_weight[bucket] += weight;
                    bucket_rgb[bucket][0] += r * weight;
                    bucket_rgb[bucket][1] += g * weight;
                    bucket_rgb[bucket][2] += b * weight;
                }
            }
        }
    }

    let (best_bucket, best_weight) = bucket_weight
        .iter()
        .copied()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .unwrap_or((0, 0.0));

    if best_weight <= 0.5 {
        return AmbientPalette::neutral();
    }

    let avg = [
        bucket_rgb[best_bucket][0] / best_weight,
        bucket_rgb[best_bucket][1] / best_weight,
        bucket_rgb[best_bucket][2] / best_weight,
    ];
    let (h, s, _) = rgb_to_hsl(avg[0], avg[1], avg[2]);

    AmbientPalette {
        accent: hsl_to_rgb(h, s.clamp(0.32, 0.62), 0.62),
        glow_tint: hsl_to_rgb(h, s.clamp(0.30, 0.54), 0.16),
        shadow: hsl_to_rgb(h, s.clamp(0.28, 0.50), 0.08),
    }
}

fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = 0.5 * (max + min);
    let delta = max - min;
    if delta <= 1e-5 {
        return (0.0, 0.0, l);
    }
    let s = delta / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
    let mut h = if (max - r).abs() <= 1e-6 {
        ((g - b) / delta) % 6.0
    } else if (max - g).abs() <= 1e-6 {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    h /= 6.0;
    if h < 0.0 {
        h += 1.0;
    }
    (h.clamp(0.0, 0.9999), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> [f32; 3] {
    if s <= 1e-5 {
        return [l, l, l];
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue = |mut t: f32| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_bgra(r: u8, g: u8, b: u8, w: u32, h: u32) -> Vec<u8> {
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            pixels.extend_from_slice(&[b, g, r, 255]);
        }
        pixels
    }

    #[test]
    fn extracts_warm_amber_and_clamps_to_cinema_range() {
        let pixels = solid_bgra(235, 130, 30, 64, 36);
        let palette = extract_ambient_bgra(&pixels, 64, 36);
        assert!(palette.accent[0] > palette.accent[2] + 0.15);
        assert!(palette.glow_tint[0] > palette.glow_tint[2]);
        // Glow stays dark enough to preserve white text legibility.
        assert!(palette.glow_tint[0] <= 0.30);
        assert!(palette.shadow[0] <= 0.16);
    }

    #[test]
    fn extracts_cool_teal_matching_rgba_and_bgra() {
        let bgra = solid_bgra(20, 170, 195, 64, 36);
        let mut rgba = Vec::with_capacity(bgra.len());
        for px in bgra.as_chunks::<4>().0 {
            rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
        assert_eq!(
            extract_ambient_bgra(&bgra, 64, 36),
            extract_ambient_rgba(&rgba, 64, 36)
        );
    }

    #[test]
    fn monochrome_and_black_images_fall_back_to_neutral() {
        let gray = solid_bgra(120, 120, 120, 64, 36);
        assert_eq!(
            extract_ambient_bgra(&gray, 64, 36),
            AmbientPalette::neutral()
        );

        let black = solid_bgra(4, 4, 4, 64, 36);
        assert_eq!(
            extract_ambient_bgra(&black, 64, 36),
            AmbientPalette::neutral()
        );
    }

    #[test]
    fn two_dimensional_sampling_sees_colors_across_wide_striped_images() {
        let (width, height) = (1024usize, 576usize);
        let mut pixels = vec![0u8; width * height * 4];
        for y in 0..height {
            for x in 0..width {
                let offset = (y * width + x) * 4;
                let (r, g, b) = if (x / 32) % 2 == 0 {
                    (230, 35, 40)
                } else {
                    (25, 55, 225)
                };
                pixels[offset..offset + 4].copy_from_slice(&[b, g, r, 255]);
            }
        }
        let palette = extract_ambient_bgra(&pixels, width as u32, height as u32);
        assert!(palette.accent[0] > palette.accent[2] + 0.15);
    }
}
