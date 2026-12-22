//! The camera, in a round bubble on the screen. It's a real window, so it's in the recording;
//! it can be dragged anywhere, and a double-click makes it bigger or smaller.

use crate::encoder::{attributes, start_media_foundation};
use crate::events::RecEvent;
use crate::reader::fit_inside;
use drawer_shell::layered::{LayeredInput, LayeredWindow};
use drawer_shell::{PixelRect, Proxy};
use image::RgbaImage;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use tiny_skia::{Paint, PathBuilder, Pixmap, PremultipliedColorU8, Stroke, Transform};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree};

const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
/// The bubble's sizes, in points.
const SIZES: [f32; 2] = [180.0, 280.0];

/// The last picture taken, and whether the app was told of one it hasn't looked at.
#[derive(Default)]
struct Latest {
    picture: Mutex<Option<RgbaImage>>,
    told: AtomicBool,
}

pub struct Camera {
    window: LayeredWindow,
    scale: f32,
    big: bool,
    latest: Arc<Latest>,
    last: Option<RgbaImage>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Camera {
    /// Opens the camera and shows its bubble at the bottom left of `area`. `picture`: what to
    /// show instead of a camera (the harness).
    pub fn show(area: PixelRect, scale: f32, proxy: Proxy<RecEvent>, picture: Option<RgbaImage>) -> Camera {
        let side = (SIZES[0] * scale).round() as u32;
        let gap = ((20.0 * scale) as i32).min(area.h as i32 / 20);
        let rect = PixelRect { x: area.x + gap, y: area.bottom() - gap - side as i32, w: side, h: side };
        let tell = proxy.clone();
        let window = LayeredWindow::new(rect, false, move |input| {
            let event = match input {
                LayeredInput::Down { .. } => RecEvent::MoveCamera,
                LayeredInput::DoubleClick { .. } => RecEvent::ResizeCamera,
                _ => return,
            };
            let _ = tell.send_event(event);
        });
        drawer_win::exclude::set_excluded(window.hwnd(), false);
        let (latest, stop) = (Arc::new(Latest::default()), Arc::new(AtomicBool::new(false)));
        let made_up = picture.is_some();
        let mut camera = Camera { window, scale, big: false, latest: latest.clone(), last: picture, stop: stop.clone(), thread: None };
        camera.draw();
        camera.window.show(false);
        if !made_up {
            camera.thread = Some(std::thread::spawn(move || {
                if let Err(e) = watch(&latest, &stop, &proxy) {
                    let _ = proxy.send_event(RecEvent::CameraFailed(e));
                }
            }));
        }
        camera
    }

    /// There's a new picture.
    pub fn arrived(&mut self) {
        self.latest.told.store(false, Ordering::Release);
        if let Some(picture) = self.latest.picture.lock().ok().and_then(|mut p| p.take()) {
            self.last = Some(picture);
            self.draw();
        }
    }

    pub fn begin_move(&self) {
        self.window.begin_move();
    }

    pub fn resize(&mut self) {
        self.big = !self.big;
        self.draw();
    }

    fn draw(&self) {
        let side = (SIZES[self.big as usize] * self.scale).round() as u32;
        let r = self.window.rect();
        // It grows and shrinks around its middle.
        let at = (r.x + (r.w as i32 - side as i32) / 2, r.y + (r.h as i32 - side as i32) / 2);
        if let Some(pixmap) = bubble(self.last.as_ref(), side, self.scale) {
            self.window.update(&pixmap, at, 255);
        }
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The middle of the picture in a circle, mirrored as people know themselves; dark until there's
/// a picture.
fn bubble(picture: Option<&RgbaImage>, side: u32, scale: f32) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(side, side)?;
    let (middle, radius) = (side as f32 / 2.0, side as f32 / 2.0 - 1.5 * scale);
    let crop = picture.map(|p| (p, p.width().min(p.height()) as f32, p.width() as f32, p.height() as f32));
    for (i, pixel) in pixmap.pixels_mut().iter_mut().enumerate() {
        let (x, y) = ((i as u32 % side) as f32 + 0.5, (i as u32 / side) as f32 + 0.5);
        let cover = (radius - ((x - middle).powi(2) + (y - middle).powi(2)).sqrt() + 0.5).clamp(0.0, 1.0);
        if cover == 0.0 {
            continue;
        }
        let color = crop.map_or([38.0, 38.0, 42.0], |(p, square, w, h)| {
            let across = 1.0 - x / side as f32;
            smooth(p, (w - square) / 2.0 + across * square, (h - square) / 2.0 + y / side as f32 * square)
        });
        let [r, g, b] = color.map(|c| (c * cover).round() as u8);
        let a = (cover * 255.0).round() as u8;
        *pixel = PremultipliedColorU8::from_rgba(r.min(a), g.min(a), b.min(a), a)?;
    }
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color_rgba8(255, 255, 255, 235);
    let edge = PathBuilder::from_circle(middle, middle, radius)?;
    pixmap.stroke_path(&edge, &paint, &Stroke { width: 3.0 * scale, ..Default::default() }, Transform::identity(), None);
    Some(pixmap)
}

/// The color at a point between pixels.
fn smooth(p: &RgbaImage, x: f32, y: f32) -> [f32; 3] {
    let (x, y) = ((x - 0.5).clamp(0.0, p.width() as f32 - 1.0), (y - 0.5).clamp(0.0, p.height() as f32 - 1.0));
    let (x0, y0) = (x as u32, y as u32);
    let (x1, y1) = ((x0 + 1).min(p.width() - 1), (y0 + 1).min(p.height() - 1));
    let (fx, fy) = (x.fract(), y.fract());
    let at = |x, y| p.get_pixel(x, y).0;
    let corners = [at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1)];
    std::array::from_fn(|i| {
        let [a, b, c, d] = corners.map(|p| p[i] as f32);
        (a * (1.0 - fx) + b * fx) * (1.0 - fy) + (c * (1.0 - fx) + d * fx) * fy
    })
}

/// The first camera Windows lists.
fn first_camera() -> windows::core::Result<Option<IMFMediaSource>> {
    unsafe {
        let wanted = attributes(1)?;
        wanted.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        MFEnumDeviceSources(&wanted, &mut list, &mut count)?;
        if list.is_null() {
            return Ok(None);
        }
        // Taking each one out releases it.
        let cameras: Vec<Option<IMFActivate>> = (0..count as usize).map(|i| std::ptr::read(list.add(i))).collect();
        CoTaskMemFree(Some(list as *const _));
        cameras.into_iter().flatten().next().map(|c| c.ActivateObject()).transpose()
    }
}

fn watch(latest: &Latest, stop: &AtomicBool, proxy: &Proxy<RecEvent>) -> Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let failed = |e: windows::core::Error| match e.code() {
        windows::Win32::Foundation::E_ACCESSDENIED => "Windows doesn't let apps use it. Turn on Camera access in Settings › Privacy & security › Camera".to_string(),
        _ => format!("Another app may be using it ({e})"),
    };
    start_media_foundation().map_err(failed)?;
    let source = first_camera().map_err(failed)?.ok_or("No camera was found")?;
    let result = read(&source, latest, stop, proxy).map_err(failed);
    unsafe {
        let _ = source.Shutdown();
    }
    result
}

fn read(source: &IMFMediaSource, latest: &Latest, stop: &AtomicBool, proxy: &Proxy<RecEvent>) -> windows::core::Result<()> {
    unsafe {
        let options = attributes(1)?;
        options.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromMediaSource(source, &options)?;
        let native = reader.GetCurrentMediaType(STREAM)?.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (w, h) = fit_inside(((native >> 32) as u32, native as u32), (640, 640));
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        kind.SetUINT64(&MF_MT_FRAME_SIZE, (w as u64) << 32 | h as u64)?;
        reader.SetCurrentMediaType(STREAM, None, &kind)?;
        while !stop.load(Ordering::Relaxed) {
            let (mut flags, mut sample) = (0, None);
            reader.ReadSample(STREAM, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            let Some(sample) = sample else { continue };
            let picture = crate::reader::picture(&sample, (w, h))?;
            if let Ok(mut slot) = latest.picture.lock() {
                *slot = Some(picture);
            }
            // One event at a time, however slow the app is.
            if !latest.told.swap(true, Ordering::AcqRel) {
                let _ = proxy.send_event(RecEvent::CameraPicture);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bubble_is_round_and_mirrored() {
        // Red on the left, blue on the right, wider than it's high.
        let picture = RgbaImage::from_fn(160, 90, |x, _| image::Rgba(if x < 80 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }));
        let b = bubble(Some(&picture), 100, 1.0).unwrap();
        let at = |x, y| b.pixel(x, y).unwrap();
        assert_eq!(at(1, 1).alpha(), 0, "the corners are clear");
        assert!(at(25, 50).blue() > 240 && at(75, 50).red() > 240, "mirrored");
        assert_eq!(at(50, 50).alpha(), 255);
        assert!(bubble(None, 100, 1.0).unwrap().pixel(50, 50).unwrap().red() < 60, "dark until there's a picture");
    }
}
