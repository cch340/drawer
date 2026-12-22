//! Drawer's layered windows (`drawer_shell::layered`), as Cropmark uses them: toasts, pins and
//! the scrolling border. Input arrives as `AppEvent::Layered { id, input }`.

use crate::PixelRect;
use crate::app::events::AppEvent;
use drawer_shell::Proxy;

pub use drawer_shell::layered::{LayeredInput, LayeredWindow};

/// A hidden layered window at `rect`. Click-through windows never take the mouse or focus.
pub fn open(id: u32, rect: PixelRect, click_through: bool, proxy: Proxy<AppEvent>) -> LayeredWindow {
    LayeredWindow::new(rect, click_through, move |input| {
        let _ = proxy.send_event(AppEvent::Layered { id, input });
    })
}
