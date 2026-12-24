//! The debug harness, for checking Clipmark without a person at the keyboard. It never
//! watches or changes the clipboard and never touches the real history or settings.
//!
//! - `--debug-popup [--query text] [--filter images] [--dark] [--accent #rrggbb] [--grab-to file.png]`:
//!   the popup over a
//!   sample history (in memory), at 120,120. Prints `WINDOW x,y,w,h "Clipmark" … HWND n`;
//!   with `--grab-to`, saves an image of the popup (and only the popup) and prints `GRABBED`.
//!   `--from-selection`: the search as Search my clips fills it in.
//! - `--debug-actions [--text "some text"] [--from-clipboard] [--query json]`: the Text actions panel over
//!   sample text (or `--text`, where `\n` is a new line), with the popup's other flags. Prints
//!   `PICKED …` when answered; types and copies nothing. `--from-clipboard`: as if nothing was
//!   selected (the real clipboard isn't read).
//! - `--debug-read`: reads the clipboard as it is (without changing it) and prints what
//!   Clipmark would do with it.

use crate::app::App;
use crate::capture::{Decision, OWN_MARKER, decide, image_clip};
use crate::events::ClipEvent;
use crate::model::NewClip;
use crate::settings::Settings;
use crate::store::Store;
use drawer_shell::PixelRect;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use winit::event_loop::EventLoop;

pub fn run(args: &[String]) -> i32 {
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let quit_after = value("--quit-after").and_then(|s| s.parse::<f32>().ok());
    drawer_win::exclude::set_show_in_captures(args.iter().any(|a| a == "--show-in-captures"));
    if args.iter().any(|a| a == "--debug-read") {
        return read();
    }
    let actions = args.iter().any(|a| a == "--debug-actions");
    if actions || args.iter().any(|a| a == "--debug-popup") {
        // `--dark` and `--accent #rrggbb`: the look Drawer's Settings would give it.
        let accent = value("--accent").and_then(|s| u32::from_str_radix(s.trim_start_matches('#'), 16).ok());
        let accent = accent.map_or(drawer_shell::theme::DEFAULT_ACCENT, |v| egui::Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
        let theme = if args.iter().any(|a| a == "--dark") { drawer_shell::theme::ThemeChoice::Dark } else { drawer_shell::theme::ThemeChoice::Light };
        if args.iter().any(|a| a == "--dark" || a == "--accent") {
            drawer_shell::theme::set_appearance(drawer_shell::theme::Appearance { theme, accent });
        }
        // `--filter collection`: the first collection (its id is only known once it's made).
        let filter = value("--filter").and_then(|f| {
            if f.eq_ignore_ascii_case("collection") {
                return Some(crate::popup::Filter::Collection(-1));
            }
            crate::popup::Filter::ALL.into_iter().find(|x| x.title().eq_ignore_ascii_case(&f))
        });
        let actions = actions.then(|| (value("--text").map_or(SAMPLE_TEXT.into(), |t| t.replace("\\n", "\n")), !args.iter().any(|a| a == "--from-clipboard")));
        return popup(actions, quit_after.unwrap_or(5.0), value("--query"), filter, value("--grab-to").map(PathBuf::from));
    }
    eprintln!("unknown debug flag; see src/debug.rs");
    2
}

fn read() -> i32 {
    let settings = Settings::default();
    match drawer_win::clipboard::read(Some(OWN_MARKER), settings.max_image_mb as usize * 1024 * 1024) {
        Ok(snap) => {
            let source = drawer_win::clipboard::owner_app().unwrap_or_default();
            println!("FORMATS {} PRIVATE {} MARKED {} SOURCE {source:?}", snap.formats.len(), snap.private, snap.marked);
            match decide(&snap, &source, &settings) {
                Decision::Keep(c) => println!(
                    "KEEP {:?} {} chars {}x{} html {} rtf {}",
                    c.kind,
                    c.text.chars().count(),
                    c.width,
                    c.height,
                    c.html.as_ref().map_or(0, Vec::len),
                    c.rtf.as_ref().map_or(0, Vec::len)
                ),
                Decision::Skip(why) => println!("SKIP {why}"),
            }
            0
        }
        Err(e) => {
            println!("ERROR {e}");
            1
        }
    }
}

/// A history like a real one: text, a link, a color, a path, files, an image, a pinned clip.
pub fn sample_store() -> Store {
    let mut store = Store::open_in_memory();
    let gradient = image::RgbaImage::from_fn(640, 360, |x, y| image::Rgba([(x * 255 / 640) as u8, (y * 255 / 360) as u8, 200, 255]));
    let clips = [
        NewClip::text("Meeting notes:\n- ship Clipmark MVP\n- review Drawer layout\n- plan the Mac version", "ONENOTE.EXE"),
        NewClip::text("#0098DA", "Figma.exe"),
        NewClip::text("Quarterly report: revenue up 12%", "WINWORD.EXE")
            .with_formatting(Some(b"Version:0.9\r\n<html><body><b>Quarterly report</b></body></html>".to_vec()), Some(b"{\\rtf1 \\b Quarterly report\\b0}".to_vec())),
        image_clip(&gradient, "SnippingTool.exe"),
        NewClip::text("git commit -m \"Add Clipmark\"", "WindowsTerminal.exe"),
        NewClip::files(&[PathBuf::from(r"C:\Users\me\Documents\report.pdf"), PathBuf::from(r"C:\Users\me\Pictures\chart.png")], "explorer.exe"),
        NewClip::text(r"C:\Users\me\AppData\Local\Clipmark\history.db", "Code.exe"),
        NewClip::text("someone@example.com", "OUTLOOK.EXE"),
        NewClip::text("https://github.com/cch340/drawer", "chrome.exe"),
        NewClip::text("你好，世界 — Unicode works too", "WeChat.exe"),
    ];
    for clip in &clips {
        let _ = store.add(clip);
        std::thread::sleep(Duration::from_millis(2));
    }
    // Pin the meeting notes.
    if let Some(first) = store.list(100).into_iter().find(|c| c.text.starts_with("Meeting")) {
        store.set_pinned(first.id, true);
        store.touch(first.id);
    }
    // A collection of table rows, as Cropmark's Split into rows makes.
    let rows = [
        ("INV-1041", "Acme Ltd", "1,200.00"),
        ("INV-1042", "Bolt Supplies", "3,480.50"),
        ("INV-1043", "Core Systems", "915.00"),
        ("INV-1044", "Delta Foods", "12,040.00"),
    ];
    let clips: Vec<NewClip> = rows
        .iter()
        .enumerate()
        .map(|(i, (a, b, c))| {
            let shade = if i % 2 == 0 { 255 } else { 244 };
            let picture = image::RgbaImage::from_fn(720, 44, |x, y| {
                let ink = (y > 16 && y < 28) && ((x > 20 && x < 120) || (x > 260 && x < 420) || (x > 600 && x < 690));
                if ink { image::Rgba([60, 60, 70, 255]) } else { image::Rgba([shade, shade, shade, 255]) }
            });
            let mut clip = image_clip(&picture, "Cropmark");
            clip.text = format!("{a}\t{b}\t{c}");
            clip
        })
        .collect();
    if let Err(e) = store.add_collection("Invoices, 18 Dec", &clips) {
        eprintln!("SAMPLE_COLLECTION_FAILED {e}");
    }
    store
}

/// What `--debug-actions` works on.
const SAMPLE_TEXT: &str = r#"{"invoice":"INV-1041","total":1200.00,"paid":false,"lines":[{"item":"Paper","qty":3},{"item":"Ink","qty":1}]}"#;

fn popup(actions: Option<(String, bool)>, quit_after: f32, query: Option<String>, filter: Option<crate::popup::Filter>, grab_to: Option<PathBuf>) -> i32 {
    let event_loop = match EventLoop::<ClipEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let proxy = drawer_shell::Proxy::new(event_loop.create_proxy());
    let mut app = App::new(proxy, Default::default(), sample_store(), Settings::path(true), false);
    let (_, scale) = drawer_win::input::work_area_at(120, 120);
    let (w, h) = if actions.is_some() { crate::actions_panel::SIZE } else { crate::popup::SIZE };
    app.debug_actions = actions;
    app.open_at_start = Some(PixelRect { x: 120, y: 120, w: (w * scale).round() as u32, h: (h * scale).round() as u32 });
    app.report_window = true;
    app.start_query = query;
    app.start_filter = filter;
    app.debug_queue = std::env::args().any(|a| a == "--queue");
    app.grab_to = grab_to;
    app.quit_at = Some(Instant::now() + Duration::from_secs_f32(quit_after));
    match event_loop.run_app(&mut app) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sample_history_has_every_kind_and_a_pin() {
        let clips = sample_store().list(100);
        assert_eq!(clips.iter().filter(|c| c.collection.is_none()).count(), 10);
        assert_eq!(clips.iter().filter(|c| c.collection.is_some()).count(), 4, "a sample collection");
        assert!(clips.iter().any(|c| c.formatted), "a formatted clip");
        assert!(clips[0].pinned && clips[0].text.starts_with("Meeting"));
        for kind in [crate::model::Kind::Text, crate::model::Kind::Image, crate::model::Kind::Files] {
            assert!(clips.iter().any(|c| c.kind == kind), "{kind:?}");
        }
    }
}
