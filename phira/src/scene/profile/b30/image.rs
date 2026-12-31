use super::{Entry, Snapshot};
use ::image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use anyhow::{anyhow, Result};
use prpr::ui::ab_glyph::{point, Font, FontArc, PxScale, ScaleFont};
use std::io::Cursor;

const BACKGROUND: Rgb<u8> = Rgb([18, 24, 40]);
const CARD: Rgb<u8> = Rgb([31, 39, 62]);
const INK: Rgb<u8> = Rgb([247, 249, 255]);
const MUTED: Rgb<u8> = Rgb([169, 181, 209]);
const ACCENT: Rgb<u8> = Rgb([167, 177, 255]);
const GOLD: Rgb<u8> = Rgb([255, 207, 134]);
const WIDTH: u32 = 1440;
const HEIGHT: u32 = 1236;
const MARGIN: u32 = 44;
const GAP: u32 = 12;
const CARD_WIDTH: u32 = (WIDTH - 2 * MARGIN - 2 * GAP) / 3;

pub(in crate::scene::profile) fn encode_png(snapshot: &Snapshot, source: &str, player: Option<&str>) -> Result<Vec<u8>> {
    let font = FontArc::try_from_slice(include_bytes!("../../../../../assets/harmonyos.ttf")).map_err(|_| anyhow!("Invalid B30 font"))?;
    let mut canvas = Canvas {
        image: RgbImage::from_pixel(WIDTH, HEIGHT, BACKGROUND),
        font,
    };
    canvas.rect(MARGIN, 44, WIDTH - MARGIN * 2, 4, ACCENT);
    canvas.text("BEST 30", MARGIN, 70, 59., 640, INK);
    canvas.text(source, MARGIN, 139, 27., 900, MUTED);
    if let Some(player) = player {
        canvas.text(player, MARGIN, 174, 26., 920, INK);
    }
    canvas.text(&format!("RKS {:.4}", snapshot.rks), 1024, 93, 42., 365, ACCENT);
    canvas.text("PHI 3", MARGIN, 232, 30., 600, GOLD);
    canvas.text("BEST 27", MARGIN, 367, 30., 600, ACCENT);
    canvas.slots(&snapshot.phi, "PHI", 273, GOLD);
    canvas.slots(&snapshot.best, "B", 408, ACCENT);
    let mut output = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(canvas.image).write_to(&mut output, ImageFormat::Png)?;
    Ok(output.into_inner())
}

struct Canvas {
    image: RgbImage,
    font: FontArc,
}

impl Canvas {
    fn slots(&mut self, slots: &[Option<Entry>], prefix: &str, top: u32, accent: Rgb<u8>) {
        for (i, slot) in slots.iter().enumerate() {
            let x = MARGIN + (i % 3) as u32 * (CARD_WIDTH + GAP);
            let y = top + (i / 3) as u32 * 87;
            self.rect(x, y, CARD_WIDTH, 76, CARD);
            self.text(&format!("{prefix}{:02}", i + 1), x + 11, y + 12, 18., 56, accent);
            if let Some(entry) = slot {
                self.text(&entry.label, x + 72, y + 8, 26., CARD_WIDTH - 86, INK);
                self.text(
                    &format!("{:07}   {:.2}%   {:.2} → {:.3}", entry.score, entry.accuracy * 100., entry.difficulty, entry.rks),
                    x + 72,
                    y + 43,
                    19.,
                    CARD_WIDTH - 86,
                    MUTED,
                );
            } else {
                self.text("—", x + 72, y + 20, 24., CARD_WIDTH - 86, MUTED);
            }
        }
    }

    fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, color: Rgb<u8>) {
        for y in y..y + h {
            for x in x..x + w {
                self.image.put_pixel(x, y, color);
            }
        }
    }

    fn text(&mut self, text: &str, x: u32, y: u32, size: f32, width: u32, color: Rgb<u8>) {
        let font = self.font.as_scaled(PxScale::from(size));
        let mut cursor = x as f32;
        let right = (x + width) as f32;
        let baseline = y as f32 + font.ascent();
        let mut previous = None;
        for ch in text.chars() {
            let id = font.glyph_id(if ch.is_control() { ' ' } else { ch });
            cursor += previous.map_or(0., |previous| font.kern(previous, id));
            let advance = font.h_advance(id);
            if cursor + advance > right {
                break;
            }
            let mut glyph = id.with_scale(PxScale::from(size));
            glyph.position = point(cursor, baseline);
            if let Some(outline) = self.font.outline_glyph(glyph) {
                let bounds = outline.px_bounds();
                outline.draw(|gx, gy, coverage| {
                    let px = bounds.min.x as i32 + gx as i32;
                    let py = bounds.min.y as i32 + gy as i32;
                    if px >= x as i32 && px < right as i32 && (0..HEIGHT as i32).contains(&py) {
                        let pixel = self.image.get_pixel_mut(px as u32, py as u32);
                        for (channel, value) in pixel.0.iter_mut().zip(color.0) {
                            *channel = (f32::from(*channel) * (1. - coverage) + f32::from(value) * coverage).round() as u8;
                        }
                    }
                });
            }
            cursor += advance;
            previous = Some(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_png_with_both_slot_groups() {
        let snapshot = Snapshot {
            rks: 0.,
            phi: Default::default(),
            best: Default::default(),
        };
        let png = encode_png(&snapshot, "SuonasiOS", Some("Player")).unwrap();
        let decoded = ::image::load_from_memory_with_format(&png, ImageFormat::Png).unwrap().to_rgb8();
        assert_eq!(decoded.dimensions(), (WIDTH, HEIGHT));
        assert_eq!(*decoded.get_pixel(MARGIN, 273), CARD);
        assert_eq!(*decoded.get_pixel(MARGIN, 408 + 8 * 87), CARD);
    }
}
