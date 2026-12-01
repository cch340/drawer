//! The rendered screenshot as a grid of GPU textures, so a 30 000-pixel scrolling capture
//! stays under any texture size limit, and a change re-renders and re-uploads only the part of
//! the image it touched.
//!
//! Tiles always hold the whole image with every visible annotation; the crop only changes
//! which part is painted. A tile that changes while off screen is re-rendered when it next
//! scrolls into view, so opening a very tall capture renders only what's shown.

use super::view::ViewTransform;
use crate::PixelRect;
use crate::annotations::model::Annotation;
use crate::annotations::render::Renderer;
use crate::annotations::text::Fonts;
use egui::{Color32, ColorImage, Rect, TextureFilter, TextureHandle, TextureOptions, TextureWrapMode, pos2};

/// Tile side in image pixels: well under any GPU's texture limit.
pub const TILE: u32 = 512;

/// Sharp pixels when enlarged, smooth when shrunk (the Mac's interpolation rule).
const OPTIONS: TextureOptions = TextureOptions {
    magnification: TextureFilter::Nearest,
    minification: TextureFilter::Linear,
    wrap_mode: TextureWrapMode::ClampToEdge,
    mipmap_mode: Some(TextureFilter::Linear),
};

/// The (column, row) of every tile that meets `area`, row by row.
pub fn tile_range(image: (u32, u32), area: Rect) -> Vec<(u32, u32)> {
    let x0 = area.min.x.max(0.0);
    let y0 = area.min.y.max(0.0);
    let x1 = area.max.x.min(image.0 as f32);
    let y1 = area.max.y.min(image.1 as f32);
    if !(x1 > x0 && y1 > y0) {
        return Vec::new();
    }
    let t = TILE as f32;
    let (c0, c1) = ((x0 / t).floor() as u32, ((x1 / t).ceil() as u32).saturating_sub(1));
    let (r0, r1) = ((y0 / t).floor() as u32, ((y1 / t).ceil() as u32).saturating_sub(1));
    (r0..=r1).flat_map(|r| (c0..=c1).map(move |c| (c, r))).collect()
}

struct Tile {
    /// The tile's pixels in the image.
    rect: PixelRect,
    texture: Option<TextureHandle>,
    /// The part that changed since it was last rendered.
    stale: Option<PixelRect>,
}

pub struct Tiles {
    size: (u32, u32),
    cols: u32,
    tiles: Vec<Tile>,
}

impl Tiles {
    pub fn new(size: (u32, u32)) -> Self {
        let cols = size.0.div_ceil(TILE).max(1);
        let rows = size.1.div_ceil(TILE).max(1);
        let tiles = (0..rows)
            .flat_map(|r| (0..cols).map(move |c| (c, r)))
            .map(|(c, r)| {
                let (x, y) = (c * TILE, r * TILE);
                let rect = PixelRect { x: x as i32, y: y as i32, w: TILE.min(size.0 - x), h: TILE.min(size.1 - y) };
                Tile { rect, texture: None, stale: Some(rect) }
            })
            .collect();
        Tiles { size, cols, tiles }
    }

    fn tile_mut(&mut self, (c, r): (u32, u32)) -> &mut Tile {
        &mut self.tiles[(r * self.cols + c) as usize]
    }

    fn tile(&self, (c, r): (u32, u32)) -> &Tile {
        &self.tiles[(r * self.cols + c) as usize]
    }

    /// Marks `area` (image pixels; `None` for everything) as changed.
    pub fn invalidate(&mut self, area: Option<Rect>) {
        let area = area.unwrap_or_else(|| Rect::from_min_max(pos2(0., 0.), pos2(self.size.0 as f32, self.size.1 as f32)));
        let changed = PixelRect::from_rect_rounded(area);
        for at in tile_range(self.size, area) {
            let tile = self.tile_mut(at);
            if let Some(part) = changed.intersect(&tile.rect) {
                tile.stale = Some(match tile.stale {
                    Some(s) => union(s, part),
                    None => part,
                });
            }
        }
    }

    /// Renders the changed parts of the tiles that meet `visible` (image pixels) and uploads
    /// them. Returns how many image pixels were rendered.
    pub fn refresh(&mut self, ctx: &egui::Context, renderer: &Renderer, anns: &[Annotation], fonts: &Fonts, visible: Rect) -> u64 {
        let mut jobs = Vec::new();
        for at in tile_range(self.size, visible) {
            let tile = self.tile_mut(at);
            let Some(part) = tile.stale.take() else { continue };
            // A tile's first upload must cover the whole texture.
            let part = if tile.texture.is_none() { tile.rect } else { part };
            jobs.push((at, part));
        }
        let images = render_parts(renderer, anns, fonts, &jobs);
        let mut rendered = 0;
        for ((at, part), image) in jobs.into_iter().zip(images) {
            let tile = self.tile_mut(at);
            match &mut tile.texture {
                Some(texture) => {
                    let offset = [(part.x - tile.rect.x) as usize, (part.y - tile.rect.y) as usize];
                    texture.set_partial(offset, image, OPTIONS);
                }
                None => tile.texture = Some(ctx.load_texture(format!("editor tile {},{}", at.0, at.1), image, OPTIONS)),
            }
            rendered += part.w as u64 * part.h as u64;
        }
        rendered
    }

    /// Paints the tiles inside the region that are on screen (within the painter's clip).
    pub fn paint(&self, painter: &egui::Painter, view: &ViewTransform) {
        let visible = visible_area(view, painter.clip_rect());
        for at in tile_range(self.size, visible) {
            let tile = self.tile(at);
            let Some(texture) = &tile.texture else { continue };
            let whole = tile.rect.to_rect();
            let part = whole.intersect(view.region);
            if !part.is_positive() {
                continue;
            }
            let uv = Rect::from_min_max(
                pos2((part.min.x - whole.min.x) / whole.width(), (part.min.y - whole.min.y) / whole.height()),
                pos2((part.max.x - whole.min.x) / whole.width(), (part.max.y - whole.min.y) / whole.height()),
            );
            painter.image(texture.id(), view.image_rect_to_screen(part), uv, Color32::WHITE);
        }
    }
}

/// Renders each part, spread over the CPU's cores when there's more than one (tiles don't
/// depend on each other), in the order given.
fn render_parts(renderer: &Renderer, anns: &[Annotation], fonts: &Fonts, jobs: &[((u32, u32), PixelRect)]) -> Vec<ColorImage> {
    let render = |part: &PixelRect| {
        let pixels = renderer.render_region(anns, *part, fonts);
        ColorImage::from_rgba_unmultiplied([part.w as usize, part.h as usize], pixels.as_raw())
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8).min(jobs.len());
    if threads <= 1 {
        return jobs.iter().map(|(_, part)| render(part)).collect();
    }
    std::thread::scope(|s| {
        let render = &render;
        let workers: Vec<_> = jobs
            .chunks(jobs.len().div_ceil(threads))
            .map(|chunk| s.spawn(move || chunk.iter().map(|(_, part)| render(part)).collect::<Vec<_>>()))
            .collect();
        workers.into_iter().flat_map(|w| w.join().expect("tile render panicked")).collect()
    })
}

/// The part of the region (image pixels) that shows within `clip` (screen points).
pub fn visible_area(view: &ViewTransform, clip: Rect) -> Rect {
    Rect::from_min_max(view.screen_to_image_unclamped(clip.min), view.screen_to_image_unclamped(clip.max)).intersect(view.region)
}

fn union(a: PixelRect, b: PixelRect) -> PixelRect {
    PixelRect::from_corners((a.x.min(b.x), a.y.min(b.y)), (a.right().max(b.right()), a.bottom().max(b.bottom())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    #[test]
    fn tiles_stay_under_texture_limit() {
        let t = tile_range((2560, 30000), Rect::from_min_size(pos2(0., 0.), vec2(2560., 30000.)));
        assert_eq!(t.len(), 5 * 59);
        const { assert!(TILE <= 8192) };
    }
    #[test]
    fn tile_range_covers_partial_area() {
        assert_eq!(tile_range((2000, 2000), Rect::from_min_max(pos2(500., 10.), pos2(530., 20.))), vec![(0, 0), (1, 0)]);
    }
    #[test]
    fn tile_range_ignores_area_outside_the_image() {
        assert!(tile_range((100, 100), Rect::from_min_max(pos2(200., 0.), pos2(300., 50.))).is_empty());
        assert!(tile_range((100, 100), Rect::NOTHING).is_empty());
        assert_eq!(tile_range((1024, 600), Rect::from_min_max(pos2(-50., -50.), pos2(512., 512.))), vec![(0, 0)]);
    }

    fn white(w: u32, h: u32) -> Renderer {
        Renderer::new(image::RgbaImage::from_pixel(w, h, image::Rgba([255, 255, 255, 255])))
    }

    #[test]
    fn edge_tiles_are_cut_to_the_image() {
        let t = Tiles::new((1100, 600));
        assert_eq!(t.tiles.len(), 3 * 2);
        assert_eq!(t.tile((2, 1)).rect, PixelRect { x: 1024, y: 512, w: 76, h: 88 });
    }
    #[test]
    fn only_visible_tiles_render_and_only_what_changed() {
        let ctx = egui::Context::default();
        let r = white(1100, 1100);
        let mut t = Tiles::new((1100, 1100));
        let top_left = Rect::from_min_size(pos2(0., 0.), vec2(300., 300.));
        assert_eq!(t.refresh(&ctx, &r, &[], Fonts::shared(), top_left), 512 * 512);
        assert_eq!(t.refresh(&ctx, &r, &[], Fonts::shared(), top_left), 0);
        t.invalidate(Some(Rect::from_min_max(pos2(500., 10.), pos2(530.5, 20.))));
        let everything = Rect::from_min_size(pos2(0., 0.), vec2(1100., 1100.));
        // Tile (0,0) re-renders just 12 × 10 px (the area rounded outward); every other tile
        // is new, so it renders whole.
        let rest = 1100 * 1100 - 512 * 512;
        assert_eq!(t.refresh(&ctx, &r, &[], Fonts::shared(), everything), 12 * 10 + rest);
    }
}
