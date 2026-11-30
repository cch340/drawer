//! The debug harness: opens or runs one part of the app on demand, so a change can be
//! checked by reading output files, printed values or screenshots, without key presses.
//! Port of the Mac `DebugHarness`. Every flag starts with `--debug-`; shared options:
//! `--out <path>`, `--quit-after <seconds>`, `--show-in-captures`.

use crate::annotations::model::{Annotation, PALETTE, Shape};
use crate::annotations::pixels::span;
use crate::annotations::render::Renderer;
use crate::annotations::text::Fonts;
use egui::{Color32, Rect, pos2, vec2};
use image::RgbaImage;

/// Options every debug flag shares.
pub struct Options {
    pub out: Option<String>,
    pub quit_after: Option<f32>,
    pub show_in_captures: bool,
}

/// The value after `name`, if present.
pub fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

pub fn run(args: &[String]) -> i32 {
    let options = Options {
        out: arg(args, "--out"),
        quit_after: arg(args, "--quit-after").and_then(|s| s.parse().ok()),
        show_in_captures: args.iter().any(|a| a == "--show-in-captures"),
    };
    let Some(flag) = args.iter().find(|a| a.starts_with("--debug-")).cloned() else { return 1 };
    let result = match flag.as_str() {
        "--debug-render" => render(args, &options),
        other => Err(format!("unknown flag {other}")),
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// The image path given right after the flag.
fn image_arg(args: &[String], flag: &str) -> Result<RgbaImage, String> {
    let path = arg(args, flag).ok_or(format!("{flag} needs an image path"))?;
    image::open(&path).map(|i| i.to_rgba8()).map_err(|e| format!("couldn't open {path}: {e}"))
}

fn save(image: &RgbaImage, path: &str) -> Result<(), String> {
    image.save(path).map_err(|e| format!("couldn't write {path}: {e}"))
}

/// `--debug-render img.png --out out.png`: one of every annotation type, positioned as in
/// the Mac harness, plus the ruler's span for the center pixel.
fn render(args: &[String], options: &Options) -> Result<(), String> {
    let image = image_arg(args, "--debug-render")?;
    let notes = render_sample(1.0);
    let renderer = Renderer::new(image.clone());
    let out = renderer.export(&notes, None, Fonts::shared());
    if let Some(path) = &options.out {
        save(&out, path)?;
        println!("wrote {path}");
    }
    let (cx, cy) = (image.width() / 2, image.height() / 2);
    let s = span(&image, cx, cy, 12);
    println!("RULER span {},{},{},{}", s.left, s.right, s.top, s.bottom);
    Ok(())
}

/// One of each annotation type (Mac `DebugHarness.renderSample`), with Chinese text added.
pub fn render_sample(scale: f32) -> Vec<Annotation> {
    let (red, w, f) = (PALETTE[0].1, 3.0 * scale, 20.0 * scale);
    let purple = Color32::from_rgb(0xAF, 0x52, 0xDE);
    let a = |shape: Shape, color: Color32| Annotation { shape, color, line_width: w, font_size: f };
    let r = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pos2(x, y), vec2(w, h));
    vec![
        a(Shape::Highlight(r(30., 60., 380., 50.)), PALETTE[2].1),
        a(Shape::Arrow { from: pos2(60., 440.), to: pos2(300., 200.) }, red),
        a(Shape::Line { from: pos2(450., 420.), to: pos2(760., 420.) }, PALETTE[4].1),
        a(Shape::Box(r(420., 100., 140., 90.)), red),
        a(Shape::Oval(r(600., 100., 150., 90.)), PALETTE[3].1),
        a(Shape::Pen(vec![pos2(450., 470.), pos2(500., 440.), pos2(550., 480.), pos2(600., 445.)]), purple),
        a(Shape::Step { at: pos2(120., 300.) }, red),
        a(Shape::Step { at: pos2(200., 360.) }, red),
        a(Shape::Text { text: "Label 你好".into(), at: pos2(230., 330.) }, PALETTE[1].1),
        a(Shape::Blur(r(410., 290., 360., 50.)), red),
    ]
}
