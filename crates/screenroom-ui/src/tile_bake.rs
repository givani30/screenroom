/// Pre-bakes the media card bottom scrim and antialiased rounded corners into a
/// straight-alpha BGRA image buffer so GPUI can draw it as a single plain sprite.
#[cfg(any(target_os = "android", test))]
pub(crate) fn bake_media_tile_bgra(pixels: &mut [u8], width: u32, height: u32) {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || pixels.len() != w * h * 4 {
        return;
    }

    // Match card()'s bottom scrim: linear_gradient(180deg, 0x090c1200 @ 0.42, 0x090c12d8 @ 1.0).
    let inv_h = 1.0 / height as f32;
    for y in 0..h {
        let frac = (y as f32 + 0.5) * inv_h;
        if frac <= 0.42 {
            continue;
        }
        let t = ((frac - 0.42) / 0.58).clamp(0.0, 1.0);
        let alpha = (t * (0xd8 as f32 / 255.0) * 256.0).round() as u32;
        if alpha == 0 {
            continue;
        }
        let inv = 256 - alpha;
        let row = &mut pixels[y * w * 4..(y + 1) * w * 4];
        for px in row.chunks_exact_mut(4) {
            px[0] = ((u32::from(px[0]) * inv + 0x12 * alpha + 128) >> 8) as u8;
            px[1] = ((u32::from(px[1]) * inv + 0x0c * alpha + 128) >> 8) as u8;
            px[2] = ((u32::from(px[2]) * inv + 0x09 * alpha + 128) >> 8) as u8;
        }
    }

    // Match 0.5625 rem radius on a 12.375 rem card (ratio 1 / 22 of card width).
    let radius = width as f32 / 22.0;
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

#[cfg(test)]
mod tests {
    use super::bake_media_tile_bgra;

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
}
