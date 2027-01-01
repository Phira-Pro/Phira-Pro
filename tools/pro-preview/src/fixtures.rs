// The preview and the native visual test use the same twelve sample illustrations.
pub fn sample_covers(bytes: &[u8]) -> impl Iterator<Item = image::RgbaImage> {
    let sheet = image::load_from_memory(bytes).unwrap().into_rgba8();
    let (w, h) = sheet.dimensions();
    // Exclude the colour bleed at cell boundaries.
    (0..12).map(move |i| image::imageops::crop_imm(&sheet, (i % 3) * w / 3 + 2, (i / 3) * h / 4 + 2, w / 3 - 4, h / 4 - 4).to_image())
}
