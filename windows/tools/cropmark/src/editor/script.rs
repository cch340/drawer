//! Scripted input for the editor harness (`--debug-editor img.png --script steps.txt`), so
//! editor interactions can be checked without sending real clicks or keys to the desktop.
//!
//! One command per line, coordinates in image pixels. Blank lines and lines starting with `#`
//! are skipped.
//!
//! | Command | Does |
//! |---|---|
//! | `tool <name>` | Picks a tool by name (`arrow`, `step`, `ruler`…) or key letter |
//! | `color #RRGGBB`, `size small\|medium\|large\|xl` | Like the palette |
//! | `press x y [clicks]`, `drag x y [shift]`, `release x y` | The mouse |
//! | `key <char>\|delete\|escape\|left\|right\|up\|down\|[\|]` | A canvas key |
//! | `type <text>`, `commit` | Types into the open text field (appending), then commits it |
//! | `undo`, `redo`, `zoom <percent>\|fit` | As in the editor |
//! | `export <path.png>` | Writes the finished image; `%VAR%` expands from the environment |
//! | `assert-count N` | Fails unless there are N annotations |
//! | `assert-pixel x y #RRGGBB tol` | Fails unless that pixel (with annotations) is within `tol` per channel |
//! | `print` | Prints the canvas state |

use super::canvas::{Canvas, CanvasKey};
use super::view::ZoomMode;
use crate::PixelRect;
use crate::annotations::model::{StrokeSize, Tool};
use crate::annotations::pixels::Rgb;
use crate::annotations::text::Fonts;
use egui::{Color32, Pos2, pos2};
use std::time::Duration;

/// Runs one script line on the canvas. `Ok(Some(text))` is something to print.
pub fn run_line(canvas: &mut Canvas, line: &str, fonts: &Fonts) -> Result<Option<String>, String> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return Ok(None);
    }
    let (command, rest) = line.split_once(char::is_whitespace).map_or((line, ""), |(c, r)| (c, r.trim()));
    let args: Vec<&str> = rest.split_whitespace().collect();
    // Hit testing needs the zoom; a script at Fit uses 100%.
    let zoom_px = match canvas.zoom_mode {
        ZoomMode::Percent(p) => p / 100.0,
        ZoomMode::Fit => 1.0,
    };
    match command {
        "tool" => canvas.set_tool(tool_named(rest)?),
        "color" => canvas.set_color(color(one(&args)?)?),
        "size" => canvas.set_size(size_named(one(&args)?)?),
        "press" => {
            let clicks = match args.get(2) {
                Some(n) => n.parse().map_err(|_| format!("clicks should be a number, not {n}"))?,
                None => 1,
            };
            canvas.press(point(&args, 2, 3)?, clicks, zoom_px);
        }
        "drag" => {
            let shift = match args.get(2) {
                None => false,
                Some(&"shift") => true,
                Some(other) => return Err(format!("expected shift, not {other}")),
            };
            canvas.drag_to(point(&args, 2, 3)?, shift, zoom_px);
        }
        "release" => canvas.release(point(&args, 2, 2)?),
        "key" => {
            canvas.key(key_named(one(&args)?)?);
        }
        "type" => {
            // Everything after "type " is typed, spaces included.
            let typed = line.strip_prefix("type").unwrap_or("").strip_prefix(' ').unwrap_or("");
            let current = canvas.text_edit().ok_or("no text is being typed (press with the Text tool first)")?.text.clone();
            canvas.set_text(&(current + typed));
        }
        "commit" => canvas.commit_text(),
        "undo" => canvas.undo(),
        "redo" => canvas.redo(),
        "zoom" => canvas.set_zoom(match one(&args)? {
            "fit" => ZoomMode::Fit,
            p => ZoomMode::Percent(number(p)?),
        }),
        "export" => {
            if rest.is_empty() {
                return Err("export needs a path".into());
            }
            let path = std::path::PathBuf::from(expand_env(rest));
            let image = canvas.render_final(fonts);
            crate::ui::png::write_png(&image, canvas.scale, &path).map_err(|e| format!("couldn't write {}: {e}", path.display()))?;
            return Ok(Some(format!("exported {} ({}×{})", path.display(), image.width(), image.height())));
        }
        "assert-count" => {
            let n: usize = one(&args)?.parse().map_err(|_| "assert-count needs a number".to_string())?;
            let found = canvas.state.annotations.len();
            if found != n {
                return Err(format!("expected {n} annotations, found {found}"));
            }
        }
        "assert-pixel" => {
            let &[x, y, hex, tol] = &args[..] else { return Err("assert-pixel needs x y #RRGGBB tolerance".into()) };
            let (x, y) = (number(x)?, number(y)?);
            let want = color(hex)?;
            let tol: u8 = tol.parse().map_err(|_| format!("tolerance should be 0–255, not {tol}"))?;
            let (w, h) = canvas.renderer.size();
            if !(x >= 0.0 && y >= 0.0 && x < w as f32 && y < h as f32) {
                return Err(format!("{x},{y} is outside the {w}×{h} image"));
            }
            let at = PixelRect { x: x as i32, y: y as i32, w: 1, h: 1 };
            let p = canvas.renderer.render_region(&canvas.visible_annotations(), at, fonts).get_pixel(0, 0).0;
            let (found, want) = (Rgb { r: p[0], g: p[1], b: p[2] }, Rgb { r: want.r(), g: want.g(), b: want.b() });
            if !found.is_close(want, tol) {
                return Err(format!("pixel {x},{y} is {}, not within {tol} of {}", found.hex(), want.hex()));
            }
        }
        "print" => return Ok(Some(describe(canvas))),
        other => return Err(format!("unknown command {other}")),
    }
    Ok(None)
}

fn one<'a>(args: &[&'a str]) -> Result<&'a str, String> {
    match args {
        [a] => Ok(a),
        _ => Err(format!("expected one value, got {}", args.len())),
    }
}

fn number(s: &str) -> Result<f32, String> {
    s.parse::<f32>().ok().filter(|v| v.is_finite()).ok_or(format!("{s} isn't a number"))
}

/// x and y from the first two arguments, with at most `max` arguments in all.
fn point(args: &[&str], min: usize, max: usize) -> Result<Pos2, String> {
    if args.len() < min || args.len() > max {
        return Err(format!("expected x y{}", if max > 2 { " and an option" } else { "" }));
    }
    Ok(pos2(number(args[0])?, number(args[1])?))
}

fn color(hex: &str) -> Result<Color32, String> {
    let digits = hex.strip_prefix('#').filter(|d| d.len() == 6).ok_or(format!("colors are #RRGGBB, not {hex}"))?;
    let v = u32::from_str_radix(digits, 16).map_err(|_| format!("colors are #RRGGBB, not {hex}"))?;
    Ok(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// A tool by its name ("arrow", "step" for Numbered step) or its key letter.
fn tool_named(name: &str) -> Result<Tool, String> {
    Tool::ALL
        .into_iter()
        .find(|t| {
            let title = t.title();
            title.eq_ignore_ascii_case(name)
                || title.rsplit(' ').next().is_some_and(|last| last.eq_ignore_ascii_case(name))
                || (name.chars().count() == 1 && name.chars().next().map(|c| c.to_ascii_lowercase()) == Some(t.key()))
        })
        .ok_or(format!("no tool called {name}"))
}

fn size_named(name: &str) -> Result<StrokeSize, String> {
    match name {
        "small" => Ok(StrokeSize::Small),
        "medium" => Ok(StrokeSize::Medium),
        "large" => Ok(StrokeSize::Large),
        "xl" => Ok(StrokeSize::ExtraLarge),
        other => Err(format!("sizes are small, medium, large and xl, not {other}")),
    }
}

fn key_named(name: &str) -> Result<CanvasKey, String> {
    Ok(match name {
        "delete" => CanvasKey::Delete,
        "escape" => CanvasKey::Escape,
        "left" => CanvasKey::Arrow { dx: -1.0, dy: 0.0 },
        "right" => CanvasKey::Arrow { dx: 1.0, dy: 0.0 },
        "up" => CanvasKey::Arrow { dx: 0.0, dy: -1.0 },
        "down" => CanvasKey::Arrow { dx: 0.0, dy: 1.0 },
        "[" => CanvasKey::Smaller,
        "]" => CanvasKey::Larger,
        s if s.chars().count() == 1 => CanvasKey::Char(s.chars().next().unwrap_or_default()),
        other => return Err(format!("no key called {other}")),
    })
}

/// The canvas state in one line, for `print`.
fn describe(c: &Canvas) -> String {
    let color = Rgb { r: c.color.r(), g: c.color.g(), b: c.color.b() }.hex();
    let kinds: Vec<&str> = c.state.annotations.iter().map(|a| a.action_name()).collect();
    let crop = c.state.crop.map_or("none".into(), |r| format!("{},{},{},{}", r.min.x, r.min.y, r.width(), r.height()));
    let text = c.text_edit().map_or("none".into(), |t| format!("{:?}", t.text));
    format!(
        "STATE tool={:?} color={color} size={:?} zoom={:?} annotations={} [{}] crop={crop} text={text} undo={}",
        c.tool,
        c.size,
        c.zoom_mode,
        kinds.len(),
        kinds.join(", "),
        c.history.undo_name().unwrap_or("none"),
    )
}

/// Expands `%NAME%` from the environment (an unknown name is left as it is).
pub fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        let after = &rest[start + 1..];
        let value = after.find('%').filter(|&end| end > 0).and_then(|end| std::env::var(&after[..end]).ok().map(|v| (v, end)));
        match value {
            Some((value, end)) => {
                out.push_str(&rest[..start]);
                out.push_str(&value);
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[..=start]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A script running in the editor window, one line per frame.
pub struct ScriptRun {
    lines: Vec<String>,
    next: usize,
    finished: bool,
    /// This frame ran a `drag` line, so its time counts.
    timing: bool,
    frame_ms: Vec<f64>,
}

impl ScriptRun {
    pub fn new(text: &str) -> Self {
        ScriptRun { lines: text.lines().map(str::to_string).collect(), next: 0, finished: false, timing: false, frame_ms: Vec::new() }
    }

    /// Runs the next line. Returns what to print: a line's output, a `FAIL` (which ends the
    /// run), or once every line has run, `FRAME_MS avg max` and `OK`.
    pub fn step(&mut self, canvas: &mut Canvas, fonts: &Fonts) -> Vec<String> {
        if self.finished {
            return Vec::new();
        }
        let Some(line) = self.lines.get(self.next).cloned() else {
            self.finished = true;
            return vec![self.frame_summary(), "OK".into()];
        };
        self.next += 1;
        self.timing = line.trim_start().starts_with("drag");
        match run_line(canvas, &line, fonts) {
            Ok(output) => output.into_iter().collect(),
            Err(why) => {
                self.finished = true;
                self.timing = false;
                vec![format!("FAIL {}: {why} (line {})", line.trim(), self.next), self.frame_summary()]
            }
        }
    }

    pub fn finished(&self) -> bool {
        self.finished
    }

    /// The time the frame took (`UiWindow::frame_done`); kept if the frame ran a `drag` line.
    pub fn frame_done(&mut self, work: Duration) {
        if std::mem::take(&mut self.timing) {
            self.frame_ms.push(work.as_secs_f64() * 1000.0);
        }
    }

    /// "FRAME_MS avg max (n frames)" for the frames that ran `drag` lines.
    fn frame_summary(&self) -> String {
        let n = self.frame_ms.len();
        let avg = if n == 0 { 0.0 } else { self.frame_ms.iter().sum::<f64>() / n as f64 };
        let max = self.frame_ms.iter().copied().fold(0.0, f64::max);
        format!("FRAME_MS {avg:.1} {max:.1} ({n} frames)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::model::{Shape, StrokeSize, Tool};
    use crate::editor::canvas::tests::canvas_sized;
    use crate::editor::view::ZoomMode;
    use egui::{Color32, pos2};

    fn canvas_white(w: u32, h: u32) -> Canvas {
        canvas_sized(w, h, 1.0)
    }
    fn run_all(c: &mut Canvas, lines: &[&str]) {
        for l in lines {
            assert!(run_line(c, l, Fonts::shared()).is_ok(), "{l}");
        }
    }

    #[test]
    fn script_draws_and_asserts() {
        let mut c = canvas_white(200, 100);
        for l in ["tool arrow", "color #FF3B30", "press 10 50", "drag 190 50", "release 190 50", "assert-count 1", "assert-pixel 186 50 #FF3B30 40"] {
            assert!(run_line(&mut c, l, Fonts::shared()).is_ok(), "{l}");
        }
    }

    // Beyond the brief's list.

    #[test]
    fn failing_asserts_say_why() {
        let mut c = canvas_white(200, 100);
        let e = run_line(&mut c, "assert-count 2", Fonts::shared()).unwrap_err();
        assert!(e.contains('2') && e.contains('0'), "{e}");
        let e = run_line(&mut c, "assert-pixel 10 10 #FF3B30 40", Fonts::shared()).unwrap_err();
        assert!(e.contains("#FFFFFF"), "{e}");
        assert!(run_line(&mut c, "assert-pixel 10 10 #F0F0F0 20", Fonts::shared()).is_ok());
        assert!(run_line(&mut c, "assert-pixel 500 10 #FFFFFF 0", Fonts::shared()).is_err(), "outside the image");
    }
    #[test]
    fn malformed_lines_fail() {
        let mut c = canvas_white(200, 100);
        for l in ["fly 1 2", "press x 2", "press 1", "color red", "size huge", "tool nope", "key nothing", "zoom big", "drag 1 2 sideways", "type hi"] {
            assert!(run_line(&mut c, l, Fonts::shared()).is_err(), "{l}");
        }
    }
    #[test]
    fn blank_lines_and_comments_are_skipped() {
        let mut c = canvas_white(200, 100);
        for l in ["", "   ", "# draw something"] {
            assert_eq!(run_line(&mut c, l, Fonts::shared()), Ok(None), "{l:?}");
        }
    }
    #[test]
    fn tools_by_name_or_key() {
        let mut c = canvas_white(200, 100);
        for (l, t) in [("tool step", Tool::Step), ("tool Ruler", Tool::Ruler), ("tool r", Tool::Box), ("tool select", Tool::Select)] {
            run_all(&mut c, &[l]);
            assert_eq!(c.tool, t, "{l}");
        }
    }
    #[test]
    fn typing_appends_then_commits() {
        let mut c = canvas_white(200, 100);
        run_all(&mut c, &["tool text", "press 20 20", "type 你好", "type  Cropmark", "commit", "assert-count 1"]);
        assert_eq!(c.state.annotations[0].shape, Shape::Text { text: "你好 Cropmark".into(), at: pos2(20., 20.) });
    }
    #[test]
    fn keys_sizes_and_colors() {
        let mut c = canvas_white(200, 100);
        run_all(&mut c, &["key r", "key ]", "color #007AFF"]);
        assert_eq!((c.tool, c.size, c.color), (Tool::Box, StrokeSize::Large, Color32::from_rgb(0, 0x7A, 0xFF)));
        run_all(&mut c, &["size xl", "key [", "size small"]);
        assert_eq!(c.size, StrokeSize::Small);
        run_all(&mut c, &["press 10 10", "drag 50 50 shift", "release 50 50", "tool select", "press 30 10", "release 30 10", "key right", "key delete"]);
        assert!(c.state.annotations.is_empty());
        run_all(&mut c, &["undo", "undo", "assert-count 1", "redo", "key escape"]);
    }
    #[test]
    fn zoom_and_double_click() {
        let mut c = canvas_white(200, 100);
        run_all(&mut c, &["zoom 200"]);
        assert_eq!(c.zoom_mode, ZoomMode::Percent(200.));
        run_all(&mut c, &["zoom fit", "tool text", "press 20 20", "type hi", "commit", "tool select", "press 21 21 2", "type !", "commit"]);
        assert_eq!(c.zoom_mode, ZoomMode::Fit);
        assert_eq!(c.state.annotations[0].shape, Shape::Text { text: "hi!".into(), at: pos2(20., 20.) });
    }
    #[test]
    fn export_writes_the_png() {
        let mut c = canvas_white(200, 100);
        let path = crate::settings::tests::tempdir().join("out.png");
        let out = run_line(&mut c, &format!("export {}", path.display()), Fonts::shared()).unwrap();
        assert!(out.is_some_and(|s| s.contains("200×100")));
        assert_eq!(image::open(&path).unwrap().width(), 200);
        assert!(run_line(&mut c, r"export C:\no\such\folder\x.png", Fonts::shared()).is_err());
    }
    #[test]
    fn print_describes_the_state() {
        let mut c = canvas_white(200, 100);
        run_all(&mut c, &["press 10 10", "drag 90 90", "release 90 90"]);
        let s = run_line(&mut c, "print", Fonts::shared()).unwrap().unwrap();
        assert!(s.contains("tool=Arrow") && s.contains("annotations=1"), "{s}");
    }
    #[test]
    fn env_vars_expand() {
        let temp = std::env::var("TEMP").unwrap();
        assert_eq!(expand_env(r"%TEMP%\x.png"), format!(r"{temp}\x.png"));
        assert_eq!(expand_env("%NO_SUCH_VAR_CM%/a"), "%NO_SUCH_VAR_CM%/a");
        assert_eq!(expand_env("plain 100%"), "plain 100%");
    }
    #[test]
    fn a_run_prints_ok_and_frame_times_for_drag_lines() {
        let mut c = canvas_white(200, 100);
        let mut run = ScriptRun::new("tool arrow\n\npress 10 10\ndrag 50 50\ndrag 90 50\nrelease 90 50\nassert-count 1\n");
        let mut out = Vec::new();
        let mut ms = 0;
        while !run.finished() {
            out.extend(run.step(&mut c, Fonts::shared()));
            ms += 2;
            run.frame_done(Duration::from_millis(ms));
        }
        // Only the two drag frames count: 8 ms and 10 ms.
        assert_eq!(out, vec!["FRAME_MS 9.0 10.0 (2 frames)".to_string(), "OK".to_string()]);
        assert!(run.step(&mut c, Fonts::shared()).is_empty());
    }
    #[test]
    fn a_run_stops_at_the_first_failure() {
        let mut c = canvas_white(200, 100);
        let mut run = ScriptRun::new("assert-count 0\nassert-count 3\nkey r");
        let mut out = Vec::new();
        while !run.finished() {
            out.extend(run.step(&mut c, Fonts::shared()));
        }
        assert_eq!(out.len(), 2, "{out:?}");
        assert!(out[0].starts_with("FAIL assert-count 3: ") && out[0].ends_with("(line 2)"), "{out:?}");
        assert!(out[1].starts_with("FRAME_MS"), "{out:?}");
        assert_eq!(c.tool, Tool::Arrow, "nothing runs after a failure");
    }
}
