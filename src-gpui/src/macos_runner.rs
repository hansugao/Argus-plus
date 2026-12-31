//! The macOS menu bar runner: RunCat365's five cat silhouettes rendered for
//! the status item, and the CPU-driven pace shared with the Windows tray.

use std::io::Cursor;
use std::sync::OnceLock;

pub(crate) const FRAMES: usize = 5;

/// Wrap at the end of the artwork, not at the integer's maximum.
pub(crate) fn next_frame(frame: usize) -> usize {
    (frame + 1) % FRAMES
}

/// The cat's menu bar size in points and its backing pixels at 2x. The
/// frames are wider than they are tall; the image is fitted to the 22 pt
/// menu bar thickness so the status item keeps the standard height.
pub(crate) const POINT_WIDTH: f64 = 24.0;
pub(crate) const POINT_HEIGHT: f64 = 22.0;
const PIXEL_SIZE: usize = 48;
const SOURCE_SIDE: usize = 32;

/// The template mask used while the runner has no warning colour.
pub(crate) const INK: [u8; 3] = [0, 0, 0];

/// RunCat365's pace: 500 / max(1, CPU% / 5) ms per frame, capped at 40 fps.
pub(crate) fn interval_ms(cpu: Option<u8>) -> u64 {
    let load = f32::from(cpu.unwrap_or(0).min(100));
    let rate = (load / 5.).max(1.);
    (500. / rate).round() as u64
}

/// A warning colour for the menu bar background, or none for the normal
/// template frame.
pub(crate) fn warning_color(level: u8, dark: bool) -> Option<[u8; 3]> {
    match (level, dark) {
        (1, false) => Some([0xc2, 0x7a, 0x00]),
        (1, true) => Some([0xf4, 0xb4, 0x46]),
        (2, false) => Some([0xc4, 0x2b, 0x1c]),
        (2, true) => Some([0xff, 0x6b, 0x6b]),
        _ => None,
    }
}

struct Frames {
    coverage: [[u8; SOURCE_SIDE * SOURCE_SIDE]; FRAMES],
}

fn frames() -> Option<&'static Frames> {
    static CACHE: OnceLock<Option<Frames>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            const SOURCES: [&[u8]; FRAMES] = [
                include_bytes!("../../resources/tray/runner/cat_0.png"),
                include_bytes!("../../resources/tray/runner/cat_1.png"),
                include_bytes!("../../resources/tray/runner/cat_2.png"),
                include_bytes!("../../resources/tray/runner/cat_3.png"),
                include_bytes!("../../resources/tray/runner/cat_4.png"),
            ];
            let mut coverage = [[0u8; SOURCE_SIDE * SOURCE_SIDE]; FRAMES];
            for (cells, source) in coverage.iter_mut().zip(SOURCES) {
                let image = image::load_from_memory_with_format(source, image::ImageFormat::Png)
                    .ok()?
                    .to_rgba8();
                if (image.width() as usize, image.height() as usize) != (SOURCE_SIDE, SOURCE_SIDE) {
                    return None;
                }
                for (cell, pixel) in cells.iter_mut().zip(image.pixels()) {
                    *cell = pixel.0[3];
                }
            }
            Some(Frames { coverage })
        })
        .as_ref()
}

/// How much of the pixel at (x, y) the source frame covers, averaging the
/// source cells under it.
fn coverage_at(frame: &[u8], side: usize, x: f32, y: f32) -> f32 {
    let source = SOURCE_SIDE as f32;
    let unit = source / side as f32;
    let left = ((x - 0.5) * unit).clamp(0., source);
    let top = ((y - 0.5) * unit).clamp(0., source);
    let right = (((x - 0.5) * unit) + unit).clamp(0., source);
    let bottom = (((y - 0.5) * unit) + unit).clamp(0., source);
    let (mut sum, mut area) = (0., 0.);
    for row in top.floor() as usize..bottom.ceil() as usize {
        let vertical = (bottom.min(row as f32 + 1.) - top.max(row as f32)).max(0.);
        for column in left.floor() as usize..right.ceil() as usize {
            let horizontal = (right.min(column as f32 + 1.) - left.max(column as f32)).max(0.);
            let weight = horizontal * vertical;
            sum += f32::from(frame[row * SOURCE_SIDE + column]) / 255. * weight;
            area += weight;
        }
    }
    if area > 0. { sum / area } else { 0. }
}

/// One frame as a coloured RGBA PNG for a menu bar image.
pub(crate) fn frame_png(frame: u8, color: [u8; 3]) -> Option<Vec<u8>> {
    let frame = &frames()?.coverage[usize::from(frame) % FRAMES];
    let mut pixels = vec![0u8; PIXEL_SIZE * PIXEL_SIZE * 4];
    for y in 0..PIXEL_SIZE {
        for x in 0..PIXEL_SIZE {
            let alpha = (coverage_at(frame, PIXEL_SIZE, x as f32 + 0.5, y as f32 + 0.5) * 255.)
                .round()
                .clamp(0., 255.) as u8;
            let at = (y * PIXEL_SIZE + x) * 4;
            pixels[at..at + 4].copy_from_slice(&[color[0], color[1], color[2], alpha]);
        }
    }
    let image = image::RgbaImage::from_raw(PIXEL_SIZE as u32, PIXEL_SIZE as u32, pixels)?;
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::{FRAMES, PIXEL_SIZE, frame_png, interval_ms, next_frame, warning_color};

    #[test]
    fn the_five_frame_cycle_is_unbroken_after_256_ticks() {
        let mut frame = 0;
        for step in 1..=1024 {
            frame = next_frame(frame);
            assert_eq!(frame, step % FRAMES);
        }
    }

    #[test]
    fn the_pace_is_run_cat_365s_and_tops_out_at_forty_frames_a_second() {
        assert_eq!(interval_ms(None), 500);
        assert_eq!(interval_ms(Some(0)), 500);
        assert_eq!(interval_ms(Some(25)), 100);
        assert_eq!(interval_ms(Some(50)), 50);
        assert_eq!(interval_ms(Some(100)), 25);
    }

    #[test]
    fn warning_colours_follow_the_menu_bar_appearance() {
        assert_eq!(warning_color(0, false), None);
        assert_eq!(warning_color(0, true), None);
        assert_eq!(warning_color(1, false), Some([0xc2, 0x7a, 0x00]));
        assert_eq!(warning_color(1, true), Some([0xf4, 0xb4, 0x46]));
        assert_eq!(warning_color(2, false), Some([0xc4, 0x2b, 0x1c]));
        assert_eq!(warning_color(2, true), Some([0xff, 0x6b, 0x6b]));
    }

    #[test]
    fn every_cat_frame_renders_distinct_pixels() {
        let mut rendered = Vec::new();
        for frame in 0..FRAMES as u8 {
            let png = frame_png(frame, [0, 0, 0]).unwrap();
            let image = image::load_from_memory(&png).unwrap().to_rgba8();
            assert_eq!(
                (image.width(), image.height()),
                (PIXEL_SIZE as u32, PIXEL_SIZE as u32)
            );
            assert!(image.pixels().any(|pixel| pixel.0[3] > 0));
            rendered.push(image);
        }
        assert_ne!(rendered[0], rendered[1]);
        assert_ne!(rendered[2], rendered[3]);
    }
}
