//! The debug harness.
//!
//! - `--debug-record --area x,y,w,h --out file.mp4 [--seconds 5] [--fps 60] [--no-sound] [--mic]
//!   [--no-cursor] [--border] [--software] [--pause-at S --pause-for S]`: records that part of
//!   the screen, as it is, and prints what's in the file. The microphone is off unless asked for.
//! - `--debug-record-check --out file.mp4 [--seconds 20] [--full] [the options above]`: records a small
//!   test window (at the bottom left, or `--at x,y`) that flashes with a very quiet tone, reads
//!   the file back, and prints PASS or FAIL for sync, colors, frames and length. `--full`: the whole first screen,
//!   covered with a drawn picture. `--pause-at S --stop-paused` stops during the pause, and
//!   `--stop-at S` just stops: both check only that nothing from after S is in the file. With
//!   `--stall-at S --stall-for S` the encoder takes nothing for that long, as on a busy PC (from
//!   at most 0.15 s before the pause or the stop: further behind, frames are left out).
//! - `--debug-video file.mp4 [--pattern]`: what's in a file, or how a recording of the test
//!   window came out.
//! - `--debug-video-finish cut-off.mp4 --out file.mp4`: makes an ordinary MP4 of a recording that
//!   was cut off.
//! - `--debug-screenmark picker|ready|counting|recording|paused|saving|done [--grab-to f.png]
//!   [--quit-after S]`: that window, over made-up content. Nothing is recorded.
//! - `--debug-screenmark flow --out folder`: records a drawn window for real, with the bar over it,
//!   and compares a frame with what was drawn.
//! - `--debug-screenmark polish --out folder [--grab-to f.png]`: records to be polished, and ends in
//!   the editor. `--debug-screenmark editor --file f.mp4 [--grab-to f.png] [--play] [--gif]`: the editor over a file.
//! - `--debug-export f.mp4 --out out.mp4|out.gif [--from S] [--to S] [--shape square|wide|tall]
//!   [--background 0-7] [--zoom] [--side 800] [--gif-fps 15]`: what the editor's Save makes, how long
//!   it takes, and for a GIF how good the guess of its size is. `--sample-track`: makes up a pointer.
//! - `--debug-compress f.mp4 --out out.mp4 [--goal best|balanced|small|25]` (a number: at most that
//!   many MB): what Compress a Video makes, next to what it said it would.
//!   `--debug-screenmark compress --file f.mp4 [--goal …] [--grab-to f.png] [--play]`: its window over a file
//!   (`--play`: and compress it, to next to it). `--cancel-after S` cancels `--debug-compress`.
//! - `--debug-screenmark effects --out folder --grab-to f.png`: the same with a ring, a shortcut and
//!   the camera's bubble (a drawn face), and saves a frame of the recording.

use crate::app::App;
use crate::check;
use crate::clock::{SECOND, Timeline};
use crate::events::{Finished, RecEvent};
use crate::host::Stage;
use crate::pattern::Pattern;
use crate::picker::Picker;
use crate::pointer::Seen;
use crate::recorder::{Options, Recording, Report};
use crate::sound::Source;
use drawer_shell::PixelRect;
use drawer_shell::layered::LayeredWindow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

/// What `--debug-screenmark` opens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Show {
    Picker,
    Stage(Stage),
    Paused,
    Panel,
    /// Rings, a shortcut and the camera's bubble (a drawn face) over a drawn window.
    Effects,
    /// A real recording of a drawn window, from the bar to the panel.
    Flow,
    /// The same, made to be polished: it ends in the editor.
    Polish,
    /// The editor, over a file.
    Editor,
    /// The window that makes a video smaller, over a file.
    Compress,
}

fn show_named(name: &str) -> Option<Show> {
    Some(match name {
        "picker" => Show::Picker,
        "ready" => Show::Stage(Stage::Ready),
        "counting" => Show::Stage(Stage::Counting(3)),
        "recording" => Show::Stage(Stage::Recording),
        "paused" => Show::Paused,
        "saving" => Show::Stage(Stage::Saving),
        "done" => Show::Panel,
        "flow" => Show::Flow,
        "polish" => Show::Polish,
        "editor" => Show::Editor,
        "compress" => Show::Compress,
        "effects" => Show::Effects,
        _ => return None,
    })
}

/// A drawn face to stand in for the camera.
pub(crate) fn sample_face() -> image::RgbaImage {
    image::RgbaImage::from_fn(320, 240, |x, y| {
        let within = |cx: i32, cy: i32, r: i32| (x as i32 - cx).pow(2) + (y as i32 - cy).pow(2) < r * r;
        image::Rgba(if within(130, 100, 10) || within(190, 100, 10) || (within(160, 135, 32) && y > 140) {
            [40, 30, 30, 255]
        } else if within(160, 120, 80) {
            [236, 188, 150, 255]
        } else {
            [90, 130, 150, 255]
        })
    })
}

/// A drawn picture to stand in for the screen.
fn sample_picture(w: u32, h: u32) -> image::RgbaImage {
    image::RgbaImage::from_fn(w, h, |x, y| {
        let window = (w / 5..w * 3 / 5).contains(&x) && (h / 5..h * 4 / 5).contains(&y);
        if window { image::Rgba([240, 240, 244, 255]) } else { image::Rgba([(40 + x * 60 / w) as u8, (70 + y * 60 / h) as u8, 130, 255]) }
    })
}

pub(crate) fn show(app: &mut App, what: Show, el: &winit::event_loop::ActiveEventLoop) {
    let area = PixelRect { x: 200, y: 160, w: 640, h: 360 };
    match what {
        Show::Picker => {
            let rect = PixelRect { x: 120, y: 120, w: 960, h: 600 };
            let window = PixelRect { x: 192, y: 120, w: 384, h: 360 };
            app.open_picker(rect, Picker::new(rect, Arc::new(sample_picture(960, 600)), vec![window]), false, el);
        }
        Show::Editor | Show::Compress => {}
        Show::Flow | Show::Effects | Show::Polish => {
            let picture = sample_picture(960, 600);
            let rect = PixelRect { x: 120, y: 120, w: 960, h: 600 };
            let backdrop = LayeredWindow::new(rect, false, |_| {});
            drawer_win::exclude::set_excluded(backdrop.hwnd(), false);
            let pixels = tiny_skia::Pixmap::from_vec(picture.into_raw(), tiny_skia::IntSize::from_wh(960, 600).expect("a size")).expect("its pixels");
            backdrop.update(&pixels, (120, 120), 255);
            backdrop.show(false);
            app.backdrop = Some(backdrop);
            (app.records, app.bar_inside) = (true, true);
            app.shared.settings.cursor = false;
            app.shared.settings.countdown = 1;
            app.shared.settings.clicks = false;
            app.shared.settings.polish = what == Show::Polish;
            if what == Show::Effects {
                app.shared.settings.camera = true;
                app.later(3.0, RecEvent::Pointer(Seen::Down { at: 0, x: 700, y: 300 }));
                app.later(2.5, RecEvent::Shortcut(crate::settings::Shortcut::new(0x43, drawer_win::shortcut::MOD_CONTROL)));
                app.later(2.6, RecEvent::Shortcut(crate::settings::Shortcut::new(0x43, drawer_win::shortcut::MOD_CONTROL)));
                app.later(6.0, RecEvent::Pointer(Seen::Up { at: 0 }));
            }
            app.choose(rect, el);
            app.later(0.5, RecEvent::Record);
            app.later(4.0, RecEvent::TogglePause);
            app.later(5.0, RecEvent::TogglePause);
            app.later(7.0, RecEvent::Stop);
        }
        Show::Panel => {
            let path = PathBuf::from(r"C:\Users\me\Videos\Screen Recordings\Recording 2026-12-22 at 14.05.33.mp4");
            app.open_panel(Finished { path, seconds: 83.4, size: (1280, 720), bytes: 6_400_000, picture: Some(sample_picture(640, 360)), rescued: false, edited: false, was: None }, el);
        }
        Show::Stage(_) | Show::Paused => {
            app.choose(area, el);
            match what {
                Show::Stage(Stage::Counting(n)) => app.count(n),
                Show::Stage(Stage::Ready) => {}
                _ => {
                    let start = crate::clock::now() - 754 * SECOND;
                    let mut timeline = Timeline::new(start);
                    if what == Show::Paused {
                        timeline.pause(crate::clock::now());
                    }
                    app.shared.timeline = Some(timeline);
                    app.set_stage(if let Show::Stage(s) = what { s } else { Stage::Recording });
                }
            }
        }
    }
}

fn windows(args: &[String], name: &str) -> Result<(), String> {
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let what = show_named(name).ok_or("--debug-screenmark needs picker, ready, counting, recording, paused, saving, done, flow, effects, polish, editor or compress")?;
    drawer_win::exclude::set_show_in_captures(args.iter().any(|a| a == "--show-in-captures"));
    let event_loop = winit::event_loop::EventLoop::<RecEvent>::with_user_event().build().map_err(|e| e.to_string())?;
    let dir = std::env::temp_dir().join("screenmark-harness");
    let _ = std::fs::remove_dir_all(&dir);
    let mut app = App::new(drawer_shell::Proxy::new(event_loop.create_proxy()), Default::default(), dir.join("settings.json"), false);
    app.show_at_start = Some(what);
    if matches!(what, Show::Flow | Show::Effects | Show::Polish) {
        app.shared.settings.save_folder = PathBuf::from(value("--out").ok_or("--out folder is needed")?);
    }
    if what != Show::Effects {
        app.grab_to = value("--grab-to").map(PathBuf::from);
    }
    if what == Show::Editor {
        (app.play_editor, app.gif_editor) = (args.iter().any(|a| a == "--play"), args.iter().any(|a| a == "--gif"));
        app.push(RecEvent::EditFile(Some(PathBuf::from(value("--file").ok_or("--file is needed")?))));
    }
    if what == Show::Compress {
        app.play_editor = args.iter().any(|a| a == "--play");
        app.compress_goal = value("--goal").map(|g| goal_named(&g)).transpose()?;
        app.push(RecEvent::CompressFile(Some(PathBuf::from(value("--file").ok_or("--file is needed")?))));
    }
    let seconds = value("--quit-after").and_then(|s| s.parse().ok()).unwrap_or(5.0);
    app.quit_at = Some(std::time::Instant::now() + Duration::from_secs_f32(seconds));
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    match (what, value("--grab-to")) {
        (Show::Flow, _) => same_as_drawn(&app.shared.settings.save_folder),
        (Show::Effects, Some(to)) => save_frame(&app.shared.settings.save_folder, 1.6, Path::new(&to)),
        _ => Ok(()),
    }
}

fn only_video(folder: &Path) -> Result<PathBuf, String> {
    std::fs::read_dir(folder).map_err(|e| e.to_string())?.flatten().map(|f| f.path()).find(|p| p.extension().is_some_and(|e| e == "mp4")).ok_or("no video was made".into())
}

fn save_frame(folder: &Path, seconds: f64, to: &Path) -> Result<(), String> {
    let mut frames = crate::reader::Frames::open(&only_video(folder)?, (4000, 4000)).map_err(|e| e.to_string())?;
    let frame = frames.at((seconds * SECOND as f64) as i64).map_err(|e| e.to_string())?.ok_or("no frame")?;
    frame.save(to).map_err(|e| e.to_string())
}

/// Whether a frame from the middle of the recording is the sample picture and nothing else.
fn same_as_drawn(folder: &Path) -> Result<(), String> {
    let video = only_video(folder)?;
    let mut frames = crate::reader::Frames::open(&video, (4000, 4000)).map_err(|e| e.to_string())?;
    let frame = frames.at(frames.length / 2).map_err(|e| e.to_string())?.ok_or("no frame")?;
    let drawn = sample_picture(960, 600);
    let off = frame.pixels().zip(drawn.pixels()).filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 24)).count();
    println!("{} {off} of {} pixels differ from what was drawn", if off * 500 < 960 * 600 { "PASS" } else { "FAIL" }, 960 * 600);
    Ok(())
}

pub fn run(args: &[String]) -> i32 {
    if let Some(i) = args.iter().position(|a| a == "--debug-screenmark") {
        return match windows(args, args.get(i + 1).map_or("", |s| s)) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                2
            }
        };
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let made = value("--debug-export").map(|f| export_file(args, Path::new(&f))).or_else(|| value("--debug-compress").map(|f| compress_file(args, Path::new(&f))));
    if let Some(made) = made {
        return match made {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        };
    }
    let result = if let Some(file) = value("--debug-video-finish") {
        let Some(out) = value("--out") else { return usage() };
        crate::mp4::copy(Path::new(&file), Path::new(&out), i64::MAX).map_err(|e| e.to_string()).and_then(|_| describe(Path::new(&out)))
    } else if let Some(file) = value("--debug-video") {
        let file = Path::new(&file);
        describe(file).and_then(|()| if args.iter().any(|a| a == "--pattern") { judge(file, None).map(|_| ()) } else { Ok(()) })
    } else {
        record(args)
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// A pointer that goes around the picture in five seconds and clicks twice.
fn sample_track(size: (u32, u32), length: f32) -> crate::track::Track {
    use crate::track::{Click, Keys, Move, Shape, Track, to_hex};
    let arrow = image::RgbaImage::from_fn(64, 64, |x, y| image::Rgba(if x * 3 <= y * 2 && y < 60 - x / 3 { if x > 3 && x * 3 + 9 < y * 2 { [255; 4] } else { [0, 0, 0, 255] } } else { [0; 4] }));
    let place = |t: f32| {
        let turn = t / 5000.0 * std::f32::consts::TAU;
        (size.0 as f32 * (0.5 + 0.35 * turn.cos()), size.1 as f32 * (0.5 + 0.35 * turn.sin()))
    };
    let click = |t: f32| Click(t, place(t).0, place(t).1, t + 120.0);
    Track {
        version: 1,
        width: size.0,
        height: size.1,
        scale: 1.25,
        shapes: vec![Shape { png: to_hex(&drawer_win::png::encode_png(&arrow, 1.0)), hotspot: (0.0, 0.0), width: 40.0 }],
        moves: (0..(length / 8.0) as usize).map(|i| i as f32 * 8.0).map(|t| Move(t, place(t).0, place(t).1, 0)).collect(),
        clicks: vec![click(length * 0.3), click(length * 0.4)],
        keys: vec![Keys(length * 0.35, "Ctrl+C".into())],
    }
}

fn export_file(args: &[String], file: &Path) -> Result<(), String> {
    use crate::compose::{Look, Shape};
    use crate::export::{self, GifSize, Job, Progress};
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let number = |flag: &str| value(flag).and_then(|s| s.parse::<f64>().ok());
    let frames = crate::reader::Frames::open(file, (7680, 4320)).map_err(|e| e.to_string())?;
    let length = frames.length as f64 / SECOND as f64;
    if has("--sample-track") {
        sample_track(frames.size, length as f32 * 1000.0).save(file).map_err(|e| e.to_string())?;
    }
    let track = crate::track::Track::load(file).map(Arc::new);
    let shape = match value("--shape").as_deref() {
        Some("square") => Shape::Square,
        Some("wide") => Shape::Wide,
        Some("tall") => Shape::Tall,
        _ => Shape::Same,
    };
    let zooms = track.as_ref().filter(|_| has("--zoom")).map_or(Vec::new(), |t| crate::motion::automatic(&t.clicks, length as f32 * 1000.0));
    let look = Look { shape, background: number("--background").map(|b| b as usize), zooms, keys: true, ..Default::default() };
    let at = |s: f64| (s * SECOND as f64) as i64;
    let (start, end) = (at(number("--from").unwrap_or(0.0)), at(number("--to").unwrap_or(length)).min(frames.length));
    let job = Job { from: file.into(), start, end, look, track };
    let Some(out) = value("--out").map(PathBuf::from) else { return Err("--out is needed".into()) };
    let progress = Progress::default();
    let began = std::time::Instant::now();
    if crate::panel::is_gif(&out) {
        let size = GifSize { side: number("--side").unwrap_or(800.0) as u32, fps: number("--gif-fps").unwrap_or(15.0) as u32 };
        let guess = export::estimate(&job, size, &progress)?;
        let guessed = began.elapsed();
        export::gif(&job, size, &out, &progress)?;
        let bytes = std::fs::metadata(&out).map_err(|e| e.to_string())?.len();
        println!("GUESSED {:.2} MB in {:.1}s, is {:.2} MB", guess as f64 / 1e6, guessed.as_secs_f32(), bytes as f64 / 1e6);
    } else {
        export::video(&job, &out, &progress)?;
    }
    let f = crate::app::describe(&out, false)?;
    println!("EXPORTED {:.2}s {}x{} in {:.1}s", f.seconds, f.size.0, f.size.1, began.elapsed().as_secs_f32());
    Ok(())
}

fn goal_named(name: &str) -> Result<crate::compress::Goal, String> {
    use crate::compress::{Goal, MB};
    Ok(match name {
        "best" => Goal::Best,
        "balanced" => Goal::Balanced,
        "small" => Goal::Small,
        mb => Goal::Limit(mb.parse::<u64>().map_err(|_| "--goal needs best, balanced, small or a number of MB")? * MB),
    })
}

fn compress_file(args: &[String], file: &Path) -> Result<(), String> {
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let out = PathBuf::from(value("--out").ok_or("--out is needed")?);
    if out.exists() {
        return Err("--out is there already".into());
    }
    let source = crate::compress::Source::open(file)?;
    let plan = crate::compress::plan(&source, goal_named(value("--goal").as_deref().unwrap_or("balanced"))?)?;
    println!("PLAN {plan:?}: about {:.2} MB of {:.2}", plan.bytes(source.seconds()) as f64 / 1e6, source.bytes as f64 / 1e6);
    let began = std::time::Instant::now();
    let progress = Arc::new(crate::export::Progress::default());
    if let Some(after) = value("--cancel-after").and_then(|s| s.parse().ok()) {
        let progress = progress.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs_f32(after));
            progress.cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        });
    }
    crate::compress::video(&source, plan, &out, &progress)?;
    println!("COMPRESSED in {:.1}s", began.elapsed().as_secs_f32());
    describe(&out)
}

fn usage() -> i32 {
    eprintln!("see the flags in screenmark/src/debug.rs");
    2
}

fn describe(path: &Path) -> Result<(), String> {
    let c = check::contents(path).map_err(|e| e.to_string())?;
    println!(
        "VIDEO {}x{} {:.2}s {} frames, longest gap {:.1} ms, bt709 {}, sound {}, {:.2} MB ({:.2} Mbit/s)",
        c.size.0,
        c.size.1,
        c.seconds,
        c.frames,
        c.longest_gap,
        c.marked_709,
        c.sound_seconds.map_or("none".into(), |s| format!("{s:.2}s")),
        c.bytes as f64 / 1e6,
        c.bytes as f64 * 8.0 / 1e6 / c.seconds.max(0.001),
    );
    Ok(())
}

fn numbers(text: &str) -> Option<Vec<i32>> {
    text.split(',').map(|n| n.trim().parse().ok()).collect()
}

fn record(args: &[String]) -> Result<(), String> {
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let number = |flag: &str| value(flag).and_then(|s| s.parse::<f32>().ok());
    let path = PathBuf::from(value("--out").ok_or("--out file.mp4 is needed")?);
    let checking = has("--debug-record-check");
    let seconds = number("--seconds").unwrap_or(if checking { 20.0 } else { 5.0 });
    let mut pattern = None;
    let mut backdrop = None;
    let area = if checking && has("--full") {
        // A whole screen, with a drawn picture over what's on it.
        let monitors = drawer_shell::screen::monitors();
        let rect = monitors.first().ok_or("no screen")?.rect;
        let window = backdrop.insert(LayeredWindow::new(rect, true, |_| {}));
        drawer_win::exclude::set_excluded(window.hwnd(), false);
        let size = tiny_skia::IntSize::from_wh(rect.w, rect.h).ok_or("no screen")?;
        window.update(&tiny_skia::Pixmap::from_vec(sample_picture(rect.w, rect.h).into_raw(), size).ok_or("no picture")?, (rect.x, rect.y), 255);
        window.show(false);
        pattern = Some(Pattern::show(rect.x, rect.y)?);
        rect
    } else if checking {
        let at = value("--at").and_then(|a| numbers(&a)).unwrap_or_else(|| {
            let (work, _) = drawer_win::input::work_area_at(0, 0);
            vec![work.left + 8, work.bottom - 188]
        });
        let shown = Pattern::show(at[0], at[1])?;
        pattern.insert(shown).area
    } else {
        match value("--area").and_then(|a| numbers(&a)).as_deref() {
            Some([x, y, w, h]) if *w > 0 && *h > 0 => PixelRect { x: *x, y: *y, w: *w as u32, h: *h as u32 },
            _ => return Err("--area x,y,w,h is needed".into()),
        }
    };
    let mut sources = Vec::new();
    if !has("--no-sound") {
        sources.push(Source::Computer);
    }
    if has("--mic") {
        sources.push(Source::Microphone);
    }
    let fps = number("--fps").unwrap_or(60.0) as u32;
    let paused = number("--pause-at").and(number("--pause-for")).unwrap_or(0.0) as f64;
    let options = Options {
        stall: number("--stall-at").map(|at| (at, number("--stall-for").unwrap_or(0.6))),
        hiccup: number("--hiccup-at").map(|at| (at, number("--hiccup-for").unwrap_or(1.5))),
        area,
        fps,
        cursor: !has("--no-cursor"),
        border: has("--border"),
        sources,
        hardware: !has("--software"),
        path: path.clone(),
    };
    let recording = Recording::start(options)?;
    println!("RECORDING");
    let sleep = |s: f32| std::thread::sleep(Duration::from_secs_f32(s.max(0.0)));
    let stop_paused = has("--stop-paused");
    let ends_at = number("--pause-at").filter(|_| stop_paused).or(number("--stop-at"));
    if let Some(at) = ends_at {
        sleep(at);
        if stop_paused {
            recording.pause();
            sleep(1.0);
        }
    } else if let (Some(at), Some(length)) = (number("--pause-at"), number("--pause-for")) {
        sleep(at);
        recording.pause();
        sleep(length);
        recording.resume();
        sleep(seconds - at);
    } else {
        sleep(seconds);
    }
    let report = recording.stop()?;
    println!(
        "RECORDED {:.2}s, {} frames, encoder full {} times, {} frames late; {} pictures; encoder {}; border hidden {}; hdr {}; sound adjusted {:?}",
        report.length as f64 / SECOND as f64,
        report.written,
        report.encoder_behind,
        report.late,
        report.pictures,
        report.hardware.as_deref().unwrap_or("software"),
        report.border_hidden,
        report.hdr,
        report.adjusted,
    );
    describe(&path)?;
    if let Some(at) = ends_at.filter(|_| checking) {
        let found = check::pattern(&path).map_err(|e| e.to_string())?;
        let long = report.length as f64 / SECOND as f64;
        // The window draws 60 pictures a second: one from later is many on from the frame before it.
        let ok = found.seen > 0 && found.jump < 15 && (long - at as f64).abs() < 0.2;
        println!("{} end: {long:.2} s of {at:.2}, at most {} pictures from one frame to the next", if ok { "PASS" } else { "FAIL" }, found.jump);
        return if ok { Ok(()) } else { Err("some checks failed".into()) };
    }
    if let Some(p) = &pattern {
        if !p.has_sound {
            println!("No device to play the tone on: sync isn't checked.");
        }
        if !judge(&path, Some(Made { report: &report, seconds: seconds as f64, paused, fps: fps as f64, zero: p.heard_zero() }))? {
            return Err("some checks failed".into());
        }
    }
    Ok(())
}

/// How a recording was made, to judge it by.
struct Made<'a> {
    report: &'a Report,
    /// How long it should be, and how long it was paused.
    seconds: f64,
    paused: f64,
    fps: f64,
    /// When the tone's second 0 was heard.
    zero: i64,
}

/// Prints how a recording of the test window came out; whether it's all as it should be.
fn judge(path: &Path, made: Option<Made>) -> Result<bool, String> {
    let found = check::pattern(path).map_err(|e| e.to_string())?;
    let contents = check::contents(path).map_err(|e| e.to_string())?;
    let fps = made.as_ref().map_or(60.0, |m| m.fps);
    // A frame lasts longer at a lower rate: the flash can be that much earlier or later in it.
    let slack = 1000.0 / fps - 1000.0 / 60.0;
    let mut all = true;
    let mut say = |ok: bool, what: String| {
        println!("{} {what}", if ok { "PASS" } else { "FAIL" });
        all &= ok;
    };
    let off = &found.sound_after_picture;
    if contents.sound_seconds.is_some() {
        let (min, max) = off.iter().fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
        let mean = |part: &[f64]| part.iter().sum::<f64>() / part.len().max(1) as f64;
        let third = off.len() / 3;
        // The window is drawn when the tone is heard, and on the screen two or three frames later:
        // someone watching would find the same.
        say(off.len() + 1 >= found.flashes.len() && !off.is_empty() && min > -60.0 - slack && max < 5.0 + slack,
            format!("sync: sound {:.1} ms after the picture ({min:.1} to {max:.1}), over {} of {} flashes, {} tones", mean(off), off.len(), found.flashes.len(), found.tones.len()));
        let drift = mean(&off[off.len() - third..]) - mean(&off[..third]);
        // The flash is only seen in whole frames, so it can be off by one of them.
        say(drift.abs() < 1000.0 / fps + 3.0, format!("drift: {drift:+.1} ms from the first third to the last"));
        let apart = (contents.sound_seconds.unwrap_or(0.0) - contents.seconds).abs();
        say(apart < 0.06, format!("ends: sound and picture {:.0} ms apart", apart * 1000.0));
    }
    say(found.decoded == contents.frames, format!("decodes: {} of {} frames", found.decoded, contents.frames));
    say(found.decoded > 0 && found.color_error < 8.0, format!("colors: at most {:.1} of 255 off (at {:.2} s; {} frames 8 or more); {:.0?}", found.color_error, found.worst_at, found.off_frames, found.colors));
    // The window draws 60 a second, also during a pause.
    let wanted = (found.drawn as f64 - made.as_ref().map_or(0.0, |m| m.paused) * 60.0) * fps / 60.0;
    let missed = (1.0 - found.seen as f64 / wanted.max(1.0)).max(0.0);
    say(found.seen > 0 && missed < 0.02, format!("frames: {} of the window's seen of about {wanted:.0} ({:.1}% missed)", found.seen, missed * 100.0));
    if let Some(Made { report, seconds, zero, .. }) = made {
        say((contents.seconds - seconds).abs() < 0.15, format!("length: {:.2} s of {seconds:.2}", contents.seconds));
        // Each against the moment the tone was heard, by the sound device's clock.
        let late = |times: &[f64]| {
            let by = |t: &f64| (t + (report.start - zero) as f64 / SECOND as f64 + 0.5).rem_euclid(1.0) - 0.5;
            times.iter().map(by).sum::<f64>() * 1000.0 / times.len().max(1) as f64
        };
        if zero != 0 && contents.sound_seconds.is_some() {
            let (tone, flash) = (late(&found.tones), late(&found.flashes));
            say(tone.abs() < 10.0, format!("sound: {tone:+.1} ms from when it was heard (the flash: {flash:+.1} ms)"));
        }
        let lost = report.late;
        say(lost * 100 <= report.written, format!("pace: {lost} frames lost of {}", report.written));
    }
    Ok(all)
}
