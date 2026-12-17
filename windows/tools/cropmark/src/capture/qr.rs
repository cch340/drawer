//! QR codes in a capture.

use image::RgbaImage;

/// The text of every QR code found, de-duplicated, in the order found.
pub fn read_codes(image: &RgbaImage) -> Vec<String> {
    let gray = image::imageops::grayscale(image);
    let mut prepared =
        rqrr::PreparedImage::prepare_from_greyscale(gray.width() as usize, gray.height() as usize, |x, y| {
            gray.get_pixel(x as u32, y as u32).0[0]
        });
    let mut codes: Vec<String> = Vec::new();
    for grid in prepared.detect_grids() {
        if let Ok((_, content)) = grid.decode()
            && !codes.contains(&content)
        {
            codes.push(content);
        }
    }
    codes
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use image::Rgba;

    /// A QR code for `data`, 8 px per module with a 4-module margin, black on white.
    pub(crate) fn qr_image(data: &str) -> RgbaImage {
        let code = qrcode::QrCode::new(data.as_bytes()).unwrap();
        let n = code.width() as u32;
        let colors = code.to_colors();
        let (module, margin) = (8u32, 4u32);
        let size = (n + margin * 2) * module;
        RgbaImage::from_fn(size, size, |x, y| {
            let (mx, my) = ((x / module) as i64 - margin as i64, (y / module) as i64 - margin as i64);
            let dark = mx >= 0 && my >= 0 && mx < n as i64 && my < n as i64 && colors[(my as u32 * n + mx as u32) as usize] == qrcode::Color::Dark;
            if dark { Rgba([0, 0, 0, 255]) } else { Rgba([255, 255, 255, 255]) }
        })
    }

    #[test]
    fn reads_qr() {
        assert_eq!(read_codes(&qr_image("https://example.com/cropmark")), vec!["https://example.com/cropmark".to_string()]);
    }

    #[test]
    fn blank_has_no_codes() {
        assert!(read_codes(&RgbaImage::from_pixel(200, 200, Rgba([255, 255, 255, 255]))).is_empty());
    }
}
