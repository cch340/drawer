//! The debug harness: opens or runs one part of the app on demand, so a change can be
//! checked by reading output files, printed values or screenshots, without key presses.
//! Port of the Mac `DebugHarness`. Every flag starts with `--debug-`; shared options:
//! `--out <path>`, `--quit-after <seconds>`, `--show-in-captures`, and for the flags that open
//! windows, `--lose-gpu-after <seconds>` (see `debug_windows::set_lose_gpu_after`).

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
    crate::ui::exclude::set_show_in_captures(options.show_in_captures);
    if let Some(seconds) = arg(args, "--lose-gpu-after").and_then(|s| s.parse().ok()) {
        crate::debug_windows::set_lose_gpu_after(seconds);
    }
    let result = match flag.as_str() {
        "--debug-hello" => crate::debug_windows::hello(options.quit_after),
        "--debug-exclusion" => crate::debug_windows::exclusion(),
        "--debug-toast" => crate::debug_windows::toast(options.quit_after),
        "--debug-overlay" => {
            let focus = args.iter().any(|a| a == "--focus");
            image_arg(args, "--debug-overlay").and_then(|img| crate::debug_windows::overlay(img, options.quit_after, focus))
        }
        "--debug-pin" => image_arg(args, "--debug-pin").and_then(|img| crate::debug_windows::pin(img, options.quit_after)),
        "--debug-capture" => {
            use crate::app::commands::Command;
            let mode = arg(args, "--debug-capture").unwrap_or_default();
            let focus = args.iter().any(|a| a == "--focus");
            match Command::ALL.into_iter().find(|c| c.key() == mode) {
                None => Err(format!("unknown mode {mode}")),
                Some(command) => match crate::app::run_debug_capture(command, options.quit_after, focus) {
                    0 => Ok(()),
                    _ => Err("capture failed".into()),
                },
            }
        }
        "--debug-editor" => {
            let zoom = arg(args, "--zoom").and_then(|s| s.parse().ok());
            let scroll = arg(args, "--scroll").and_then(|s| s.parse().ok());
            let script = match arg(args, "--script") {
                Some(path) => std::fs::read_to_string(&path).map(Some).map_err(|e| format!("couldn't read {path}: {e}")),
                None => Ok(None),
            };
            script.and_then(|script| {
                image_arg(args, "--debug-editor").and_then(|image| editor(image, zoom, scroll, script, options.quit_after))
            })
        }
        "--debug-render" => render(args, &options),
        "--debug-stitch" => stitch(args, &options),
        "--debug-make-tall" => make_tall(args),
        "--debug-grab" => grab(args, &options),
        "--debug-ocr" => {
            let image = image_arg(args, "--debug-ocr");
            image.map(|image| {
                let r = crate::capture::ocr::recognize(&image);
                println!("TEXT:\n{}", r.text);
                for code in r.codes {
                    println!("CODE: {code}");
                }
            })
        }
        "--debug-settings" => match arg(args, "--debug-settings").and_then(|s| s.parse::<usize>().ok()) {
            Some(n @ 0..=3) => settings_window(n, options.quit_after),
            _ => Err("--debug-settings needs a tab number 0-3 (General, Capture, Shortcuts, About)".into()),
        },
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

/// `--debug-editor img.png [--zoom P] [--scroll F] [--script steps.txt]`: the editor on an
/// image, as if captured on the monitor under the pointer (its scale), placed as the app places
/// it. `--zoom` starts at P% instead of fitting; `--scroll` starts F (0–1) of the way down.
/// `--script` runs one line per frame (see `editor::script`), printing `OK` or `FAIL …` and
/// `FRAME_MS avg max` for the frames that ran `drag` lines. It never takes focus.
/// Once shown it prints `VISIBLE yes`, or `VISIBLE no (why)` if anything but Cropmark shows in
/// its area; with a script, again as `SCRIPT DONE VISIBLE …` when the script ends. Grab it with
/// `--debug-grab --hwnd` (the `HWND` on its `WINDOW` line), which renders only this window.
fn editor(image: RgbaImage, zoom: Option<f32>, scroll: Option<f32>, script: Option<String>, quit_after: Option<f32>) -> Result<(), String> {
    use crate::app::host::{WindowKind, WindowSpec};
    use crate::editor::window::{EditorWindow, initial_rect, min_size};
    let mut shown_at: Option<std::time::Instant> = None;
    let mut reported = false;
    let mut reported_script = script.is_none();
    let report = |h: &crate::debug_windows::Harness, id, prefix: &str| match h.host.hwnd(id).ok_or("no window".to_string()).and_then(visibility) {
        Ok(()) => println!("{prefix}VISIBLE yes"),
        Err(why) => println!("{prefix}VISIBLE no ({why})"),
    };
    let check = move |h: &mut crate::debug_windows::Harness, _: &winit::event_loop::ActiveEventLoop| -> bool {
        let Some(id) = h.host.ids().first().copied() else { return false };
        if h.host.shown_after(id).is_none() {
            return false;
        }
        // Give it a few frames (the palette sizes itself on its first one).
        if !reported && shown_at.get_or_insert_with(std::time::Instant::now).elapsed() >= std::time::Duration::from_millis(400) {
            reported = true;
            report(h, id, "");
        }
        if reported && !reported_script && h.host.content_mut::<EditorWindow>(id).is_some_and(|e| e.script_finished()) {
            reported_script = true;
            report(h, id, "SCRIPT DONE ");
        }
        false // keep running until --quit-after
    };
    crate::debug_windows::run(
        quit_after,
        move |h, el| {
            let monitors = crate::capture::screen::monitors();
            let Some(m) = monitors.get(crate::capture::screen::monitor_under_cursor(&monitors)).cloned() else {
                eprintln!("no monitors");
                el.exit();
                return;
            };
            let shot = crate::Screenshot { image, scale: m.scale };
            let rect = initial_rect(shot.image.dimensions(), &m);
            let mut content = EditorWindow::new(shot, &h.settings, h.proxy.clone());
            if let Some(p) = zoom {
                content.set_zoom_percent(p);
            }
            if let Some(f) = scroll {
                content.set_debug_scroll(f);
            }
            if let Some(text) = &script {
                content.set_script(text);
            }
            let spec = WindowSpec { title: content.title(), rect, kind: WindowKind::Normal { min_size: min_size(m.scale), resizable: true }, focus: false };
            h.open(el, spec, Box::new(content));
        },
        Some(Box::new(check)),
    )
}

/// Whether the window's visible area shows nothing but Cropmark right now (see `debug_grab`).
/// Advisory: `--debug-grab --hwnd` doesn't need it, and `--debug-grab --rect` checks again.
fn visibility(hwnd: windows::Win32::Foundation::HWND) -> Result<(), String> {
    let bounds = crate::debug_grab::visible_bounds(hwnd).ok_or("its bounds can't be read")?;
    crate::debug_grab::area_is_ours(bounds)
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

/// `--debug-stitch tall.png --frame-height N --steps a,b,c [--out r.png]`: cuts frames at
/// those scroll steps, stitches them, and prints each outcome, whether the result matches
/// the original pixel for pixel, and the average time per frame.
fn stitch(args: &[String], options: &Options) -> Result<(), String> {
    use crate::scrolling::stitcher::Stitcher;
    let image = image_arg(args, "--debug-stitch")?;
    let frame_h: u32 = arg(args, "--frame-height").and_then(|s| s.parse().ok()).unwrap_or(600);
    let steps: Vec<u32> = arg(args, "--steps")
        .unwrap_or("40,120,90,250,15,300,0,180".into())
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect();
    let mut stitcher = Stitcher::new();
    let mut top = 0;
    let mut elapsed = std::time::Duration::ZERO;
    let mut frames = 0;
    for step in std::iter::once(0).chain(steps) {
        if top + step + frame_h > image.height() {
            break;
        }
        top += step;
        let frame = image::imageops::crop_imm(&image, 0, top, image.width(), frame_h).to_image();
        let start = std::time::Instant::now();
        let outcome = stitcher.add(&frame);
        elapsed += start.elapsed();
        frames += 1;
        println!("step {step:>4} at {top:>5}: {outcome:?}");
    }
    let result = stitcher.compose().ok_or("nothing stitched")?;
    let expected = image::imageops::crop_imm(&image, 0, 0, image.width(), result.height()).to_image();
    println!("{}", if result == expected { "identical to the original" } else { "DIFFERENT" });
    println!("ms/frame {:.1}", elapsed.as_secs_f64() * 1000.0 / frames as f64);
    if let Some(path) = &options.out {
        save(&result, path)?;
    }
    Ok(())
}

/// `--debug-make-tall out.png [--width W] [--height H]`: writes the stitcher's test page.
fn make_tall(args: &[String]) -> Result<(), String> {
    let path = arg(args, "--debug-make-tall").ok_or("--debug-make-tall needs an output path")?;
    let w = arg(args, "--width").and_then(|s| s.parse().ok()).unwrap_or(2560);
    let h = arg(args, "--height").and_then(|s| s.parse().ok()).unwrap_or(20_000);
    save(&crate::scrolling::stitcher::sample_page(w, h), &path)?;
    println!("wrote {path} ({w}×{h})");
    Ok(())
}

/// Parses "x,y,w,h".
pub fn parse_rect(s: &str) -> Option<crate::PixelRect> {
    let v: Vec<i64> = s.split(',').filter_map(|p| p.trim().parse().ok()).collect();
    (v.len() == 4 && v[2] > 0 && v[3] > 0).then(|| crate::PixelRect { x: v[0] as i32, y: v[1] as i32, w: v[2] as u32, h: v[3] as u32 })
}

/// `--debug-grab --hwnd N --out shot.png`: renders that one Cropmark window by itself, so
/// nothing on top of it can show. `--debug-grab --rect x,y,w,h --out shot.png`: grabs that
/// screen area, only if a check made just now finds nothing but Cropmark's windows there.
/// Anything else is `REFUSED …` (exit 1); it never grabs the whole screen. It also prints the
/// monitors and how many windows click-to-capture would see.
fn grab(args: &[String], options: &Options) -> Result<(), String> {
    use crate::capture::{screen, windows_list};
    let monitors = screen::monitors();
    for m in &monitors {
        println!("MONITOR {} {},{},{},{} {}", m.device, m.rect.x, m.rect.y, m.rect.w, m.rect.h, m.scale);
    }
    println!("WINDOWS {}", windows_list::visible_windows(std::process::id()).len());
    let path = options.out.clone().ok_or("--debug-grab needs --out")?;
    // Only ever Cropmark's own windows: the owner uses this PC.
    let image = match (arg(args, "--hwnd"), arg(args, "--rect")) {
        (Some(n), _) => {
            let n: isize = n.parse().map_err(|_| "--hwnd needs a window handle number (the HWND on a WINDOW line)")?;
            crate::debug_grab::window(windows::Win32::Foundation::HWND(n as *mut std::ffi::c_void)).map_err(|e| format!("REFUSED {e}"))?
        }
        (None, Some(s)) => {
            let rect = parse_rect(&s).ok_or("--rect needs x,y,w,h")?;
            crate::debug_grab::area_is_ours(rect).map_err(|e| format!("REFUSED {e}"))?;
            screen::capture_rect(rect)?
        }
        (None, None) => return Err("REFUSED --debug-grab needs --hwnd or --rect; it never grabs the whole screen".into()),
    };
    save(&image, &path)?;
    println!("wrote {path} ({}×{})", image.width(), image.height());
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

/// `--debug-settings 0|1|2|3`: the Settings window on General, Capture, Shortcuts or About.
/// It uses the debug settings file, a local "Open at login" flag instead of the registry, and
/// no global shortcuts, and never takes focus. Grab it with `--debug-grab --hwnd`.
fn settings_window(tab: usize, quit_after: Option<f32>) -> Result<(), String> {
    use crate::app::host::{WindowKind, WindowSpec};
    use crate::settings::window::{LoginStore, SettingsTab, SettingsWindow, WIDTH};
    crate::debug_windows::run(
        quit_after.or(Some(5.0)),
        move |h, el| {
            let monitors = crate::capture::screen::monitors();
            let Some(m) = monitors.get(crate::capture::screen::monitor_under_cursor(&monitors)).cloned() else {
                eprintln!("no monitors");
                el.exit();
                return;
            };
            let tab = SettingsTab::ALL[tab];
            let w = (WIDTH * m.scale).round() as u32;
            let hgt = (tab.initial_height() * m.scale).round() as u32;
            let rect = crate::PixelRect { x: m.work.x + 40, y: m.work.y + 40, w, h: hgt };
            let content = SettingsWindow::new(tab, Vec::new()).with_proxy(h.proxy.clone()).with_login_store(LoginStore::Local(false));
            let spec = WindowSpec {
                title: "Cropmark Settings".into(),
                rect,
                kind: WindowKind::Normal { min_size: (w, (100.0 * m.scale).round() as u32), resizable: false },
                focus: false,
            };
            h.open(el, spec, Box::new(content));
        },
        None,
    )
}
