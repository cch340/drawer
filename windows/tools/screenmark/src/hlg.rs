//! Ordinary colors out of an HLG picture, the HDR that iPhones film in. Windows' own conversion
//! makes HDR10 look right, but HLG half as bright as it should be (seen on Windows 11 26300): it
//! puts the brightest highlight where white belongs.

use crate::compose::each_band;
use image::RgbaImage;
use std::sync::OnceLock;

/// The brightness of the brightest highlight, and of white, by the standard (BT.2408).
const PEAK: f32 = 1000.0;
const WHITE: f32 = 203.0;
/// Up to this much of what the screen can show, brightness stays as it is. Above it, highlights
/// are pressed together.
const KNEE: f32 = 0.6;
const STEPS: usize = 4096;

struct Tables {
    /// From a color's signal to its light in the scene.
    scene: Vec<f32>,
    /// From the root of the scene's brightness to what a screen multiplies it by, of white.
    screen: Vec<f32>,
    /// From the root of a color's light, of white, to the video's number for it.
    code: Vec<u8>,
}

fn table<T>(f: impl Fn(f32) -> T) -> Vec<T> {
    (0..=STEPS).map(|i| f(i as f32 / STEPS as f32)).collect()
}

fn look_up<T: Copy>(table: &[T], at: f32) -> T {
    table[(at.clamp(0.0, 1.0) * STEPS as f32 + 0.5) as usize]
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| Tables {
        scene: table(|v| if v <= 0.5 { v * v / 3.0 } else { (((v - 0.559_910_7) / 0.178_832_77).exp() + 0.284_668_92) / 12.0 }),
        screen: table(|root| (root * root).powf(0.2) * PEAK / WHITE),
        code: table(|root| ((root * root).powf(1.0 / 2.4) * 255.0).round() as u8),
    })
}

/// How bright something `light` times as bright as white is shown.
fn pressed(light: f32) -> f32 {
    if light <= KNEE {
        return light;
    }
    let (t, most) = ((light - KNEE) / (1.0 - KNEE), (PEAK / WHITE - KNEE) / (1.0 - KNEE));
    KNEE + (1.0 - KNEE) * t * (1.0 + t / (most * most)) / (1.0 + t)
}

/// One pixel: brightness and the two color differences, as the video has them (0 to 1, and -0.5
/// to 0.5).
fn color(t: &Tables, y: f32, cb: f32, cr: f32) -> [u8; 4] {
    // BT.2020's.
    let signal = [y + 1.4746 * cr, y - 0.164_553 * cb - 0.571_353 * cr, y + 1.8814 * cb];
    let [r, g, b] = signal.map(|v| look_up(&t.scene, v));
    let much = look_up(&t.screen, (0.2627 * r + 0.678 * g + 0.0593 * b).sqrt());
    let brightest = r.max(g).max(b) * much;
    // All three alike, so a highlight keeps its color.
    let much = if brightest > KNEE { much * pressed(brightest) / brightest } else { much };
    let (r, g, b) = (r * much, g * much, b * much);
    // To BT.709's colors.
    let out = [1.6605 * r - 0.5876 * g - 0.0728 * b, -0.1246 * r + 1.1329 * g - 0.0083 * b, -0.0182 * r - 0.1006 * g + 1.1187 * b];
    let [r, g, b] = out.map(|v| look_up(&t.code, v.max(0.0).sqrt()));
    [r, g, b, 255]
}

/// `data`: the picture in P010, its lines without gaps.
pub fn picture(data: &[u8], (w, h): (u32, u32)) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 255]));
    let (w, h) = (w as usize, h as usize);
    let Some((light, colors)) = data.split_at_checked(w * h * 2) else { return out };
    let t = tables();
    // Ten bits, at the top of sixteen.
    let ten = |b: &[u8; 2]| (u16::from_le_bytes(*b) >> 6) as f32;
    each_band(&mut out, |y, row| {
        let light = light[y * w * 2..(y + 1) * w * 2].as_chunks::<2>().0;
        let Some(colors) = colors.get(y / 2 * w * 2..(y / 2 + 1) * w * 2) else { return };
        let colors = colors.as_chunks::<4>().0;
        for (x, p) in row.iter_mut().enumerate() {
            let c = colors[x / 2];
            let difference = |b: [u8; 2]| (ten(&b) - 512.0) / 896.0;
            *p = color(t, (ten(&light[x]) - 64.0) / 876.0, difference([c[0], c[1]]), difference([c[2], c[3]]));
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_is_white_and_highlights_stay_apart() {
        let gray = |y: f32| color(tables(), y, 0.0, 0.0);
        assert_eq!(gray(0.0)[..3], [0, 0, 0]);
        // Filmed white, and the brightest highlight.
        let white = gray(0.75);
        assert!(white[0] > 220 && white[0] < 245 && white[0].abs_diff(white[2]) < 3, "{white:?}");
        assert!(gray(1.0)[1] >= 253, "{:?}", gray(1.0));
        let steps: Vec<u8> = (0..=20).map(|i| gray(i as f32 / 20.0)[1]).collect();
        assert!(steps.windows(2).all(|w| w[0] < w[1]), "{steps:?}");
    }

    #[test]
    fn a_picture_is_read_from_its_two_parts() {
        let ten = |n: u16| (n << 6).to_le_bytes();
        // White over black, four wide, without color.
        let light = [[ten(721); 4], [ten(64); 4]].concat().concat();
        let data = [light, [ten(512); 4].concat()].concat();
        let p = picture(&data, (4, 2));
        assert!(p.get_pixel(3, 0).0[0] > 220 && p.get_pixel(0, 1).0 == [0, 0, 0, 255]);
        assert_eq!(picture(&data[..5], (4, 2)).get_pixel(1, 1).0, [0, 0, 0, 255], "cut short");
    }
}
