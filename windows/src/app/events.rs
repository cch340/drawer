//! Everything that happens in the app arrives as an `AppEvent` on the winit event loop:
//! shortcuts, tray clicks, links, results from worker threads, and requests from windows.
//! It must be `Send`, because worker threads post events through the loop's proxy.

use winit::window::WindowId;

#[derive(Debug)]
pub enum AppEvent {
    /// Wake the loop so it re-checks timers and repaints.
    Wake,
    /// A window asked to close (or its close was confirmed).
    CloseWindow(WindowId),
    /// Repaint a window soon.
    Repaint(WindowId),
    /// Input or a timer tick for a software-drawn layered window (toast, pin, border).
    Layered { id: u32, input: crate::ui::layered::LayeredInput },
}

const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<AppEvent>();
};
