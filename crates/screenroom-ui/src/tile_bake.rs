/// Pre-bakes the media card bottom scrim and antialiased rounded corners into a
/// straight-alpha BGRA image buffer so GPUI can draw it as a single plain sprite.
#[cfg(any(target_os = "android", test))]
use crate::layout;

#[cfg(any(target_os = "android", test))]
pub(crate) fn center_crop_media_tile(image: &image::DynamicImage) -> image::RgbaImage {
    image
        .resize_to_fill(320, 180, image::imageops::FilterType::Triangle)
        .into_rgba8()
}

#[cfg(any(target_os = "android", test))]
fn bake_rounded_corners_bgra(pixels: &mut [u8], width: u32, height: u32, corner_radius_ratio: f32) {
    let w = width as usize;
    let h = height as usize;
    let radius = width as f32 * corner_radius_ratio;
    let corner_span = (radius.ceil() as usize + 1).min(w / 2).min(h / 2);
    for cy in 0..corner_span {
        let dy = radius - (cy as f32 + 0.5);
        if dy <= 0.0 {
            continue;
        }
        for cx in 0..corner_span {
            let dx = radius - (cx as f32 + 0.5);
            if dx <= 0.0 {
                continue;
            }
            let dist = (dx * dx + dy * dy).sqrt() - radius;
            let cov = (0.5 - dist).clamp(0.0, 1.0);
            if cov >= 1.0 {
                continue;
            }
            for (x, y) in [
                (cx, cy),
                (w - 1 - cx, cy),
                (cx, h - 1 - cy),
                (w - 1 - cx, h - 1 - cy),
            ] {
                let idx = (y * w + x) * 4 + 3;
                pixels[idx] = ((f32::from(pixels[idx]) * cov).round() as u32).min(255) as u8;
            }
        }
    }
}

#[cfg(any(target_os = "android", test))]
pub(crate) fn bake_media_tile_bgra(pixels: &mut [u8], width: u32, height: u32) {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || pixels.len() != w * h * 4 {
        return;
    }

    // Keep the baked Android scrim aligned with card()'s GPUI gradient.
    let inv_h = 1.0 / height as f32;
    for y in 0..h {
        let frac = (y as f32 + 0.5) * inv_h;
        if frac <= layout::MEDIA_SCRIM_START_FRACTION {
            continue;
        }
        let t = ((frac - layout::MEDIA_SCRIM_START_FRACTION)
            / (1.0 - layout::MEDIA_SCRIM_START_FRACTION))
            .clamp(0.0, 1.0);
        let smooth_t = t * t * (3.0 - 2.0 * t);
        let alpha =
            (smooth_t * (layout::MEDIA_SCRIM_MAX_ALPHA as f32 / 255.0) * 256.0).round() as u32;
        if alpha == 0 {
            continue;
        }
        let inv = 256 - alpha;
        let row = &mut pixels[y * w * 4..(y + 1) * w * 4];
        for px in row.as_chunks_mut::<4>().0 {
            px[0] = ((u32::from(px[0]) * inv + 0x12 * alpha + 128) >> 8) as u8;
            px[1] = ((u32::from(px[1]) * inv + 0x0c * alpha + 128) >> 8) as u8;
            px[2] = ((u32::from(px[2]) * inv + 0x09 * alpha + 128) >> 8) as u8;
        }
    }

    bake_rounded_corners_bgra(pixels, width, height, layout::MEDIA_CORNER_RADIUS_RATIO);
}

#[cfg(any(target_os = "android", test))]
pub(crate) fn bake_app_banner_bgra(pixels: &mut [u8], width: u32, height: u32, veil_alpha: f32) {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || pixels.len() != w * h * 4 {
        return;
    }

    let alpha = (veil_alpha.clamp(0.0, 1.0) * 256.0).round() as u32;
    if alpha > 0 {
        let inv = 256 - alpha;
        for px in pixels.as_chunks_mut::<4>().0 {
            px[0] = ((u32::from(px[0]) * inv + 0x13 * alpha + 128) >> 8) as u8;
            px[1] = ((u32::from(px[1]) * inv + 0x0d * alpha + 128) >> 8) as u8;
            px[2] = ((u32::from(px[2]) * inv + 0x0a * alpha + 128) >> 8) as u8;
        }
    }

    bake_rounded_corners_bgra(pixels, width, height, layout::APP_CORNER_RADIUS_RATIO);
}

#[cfg(test)]
mod tests {
    use crate::layout;

    use super::{bake_app_banner_bgra, bake_media_tile_bgra, center_crop_media_tile};

    #[test]
    fn non_landscape_art_is_center_cropped_to_the_media_tile_ratio() {
        let mut source = image::RgbaImage::new(400, 400);
        for (_, y, pixel) in source.enumerate_pixels_mut() {
            *pixel = if y < 88 {
                image::Rgba([255, 0, 0, 255])
            } else if y < 312 {
                image::Rgba([0, 255, 0, 255])
            } else {
                image::Rgba([0, 0, 255, 255])
            };
        }
        let tile = center_crop_media_tile(&image::DynamicImage::ImageRgba8(source));
        assert_eq!(tile.dimensions(), (320, 180));
        let center = tile.get_pixel(160, 90);
        assert!(center[1] > center[0] && center[1] > center[2]);
    }

    #[test]
    fn bakes_scrim_and_rounded_corners_into_bgra_tile() {
        let (w, h) = (320u32, 180u32);
        let mut pixels = vec![255u8; (w * h * 4) as usize];
        bake_media_tile_bgra(&mut pixels, w, h);

        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * w + x) * 4) as usize;
            [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
        };

        // Top interior is untouched white.
        assert_eq!(px(160, 20), [255, 255, 255, 255]);
        let center_red: Vec<_> = (0..h).map(|y| px(160, y)[2]).collect();
        assert!(center_red.windows(2).all(|pair| pair[1] <= pair[0]));
        let onset = (layout::MEDIA_SCRIM_START_FRACTION * h as f32) as usize;
        assert!(center_red[onset] >= 250);
        assert!(255 - center_red[onset + 8] <= 8);
        assert!(center_red[onset + 8] > center_red[onset + 16]);
        // Bottom interior stays opaque and darkens toward 0x090c12 at ~0xd8/255 alpha.
        let bottom = px(160, h - 1);
        assert_eq!(bottom[3], 255);
        assert!(bottom[0] < 60 && bottom[1] < 60 && bottom[2] < 60);
        // All four extreme corner pixels are clipped to transparent.
        assert_eq!(px(0, 0)[3], 0);
        assert_eq!(px(w - 1, 0)[3], 0);
        assert_eq!(px(0, h - 1)[3], 0);
        assert_eq!(px(w - 1, h - 1)[3], 0);
    }

    #[test]
    fn bakes_app_banner_veil_and_rounded_corners() {
        let (w, h) = (256u32, 144u32);
        let mut focused = vec![255u8; (w * h * 4) as usize];
        let mut unfocused = focused.clone();
        bake_app_banner_bgra(&mut focused, w, h, 0.0);
        bake_app_banner_bgra(
            &mut unfocused,
            w,
            h,
            layout::APP_BANNER_UNFOCUSED_VEIL_ALPHA,
        );

        let px = |buf: &[u8], x: u32, y: u32| -> [u8; 4] {
            let i = ((y * w + x) * 4) as usize;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };

        assert_eq!(px(&focused, 128, 72), [255, 255, 255, 255]);
        let dimmed = px(&unfocused, 128, 72);
        assert_eq!(dimmed[3], 255);
        assert!(dimmed[0] > 200 && dimmed[0] < 220);
        assert!(dimmed[2] < dimmed[0]);
        for buf in [&focused, &unfocused] {
            assert_eq!(px(buf, 0, 0)[3], 0);
            assert_eq!(px(buf, w - 1, 0)[3], 0);
            assert_eq!(px(buf, 0, h - 1)[3], 0);
            assert_eq!(px(buf, w - 1, h - 1)[3], 0);
        }
    }
}
