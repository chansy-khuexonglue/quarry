//! Developer / documentation helpers, enabled only through environment variables.

/// True when started in scripted demo mode (`QUARRY_DEMO`).
pub fn is_demo() -> bool {
    std::env::var_os("QUARRY_DEMO").is_some()
}

/// Writes an egui screenshot to a PNG file.
pub fn save_png(path: &str, img: &eframe::egui::ColorImage) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let [w, h] = img.resolution();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
    writer.write_image_data(&bytes).map_err(|e| e.to_string())
}
