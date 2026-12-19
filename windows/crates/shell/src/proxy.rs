//! How a tool posts events to the event loop from anywhere (worker threads, window
//! callbacks). Like winit's `EventLoopProxy`, but a tool's events can travel inside another
//! event type: in Drawer, one loop runs every tool, and Cropmark's `AppEvent`s arrive wrapped
//! in Drawer's own event.

use std::sync::Arc;
use winit::event_loop::EventLoopProxy;

/// Sends `E`s to an event loop. Cheap to clone, and usable from any thread.
pub struct Proxy<E>(Arc<dyn Fn(E) -> bool + Send + Sync>);

impl<E> Clone for Proxy<E> {
    fn clone(&self) -> Self {
        Proxy(self.0.clone())
    }
}

impl<E> std::fmt::Debug for Proxy<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Proxy")
    }
}

/// The event loop has ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Closed;

impl<E: Send + 'static> Proxy<E> {
    /// Sends straight to a loop whose event type is `E`.
    pub fn new(proxy: EventLoopProxy<E>) -> Self {
        Proxy(Arc::new(move |event| proxy.send_event(event).is_ok()))
    }

    /// Sends to a loop of another event type, wrapping each event with `wrap`.
    pub fn mapped<D: Send + 'static>(proxy: EventLoopProxy<D>, wrap: fn(E) -> D) -> Self {
        Proxy(Arc::new(move |event| proxy.send_event(wrap(event)).is_ok()))
    }

    /// Sends through any function; it returns false once the loop is gone (for tests).
    pub fn from_fn(send: impl Fn(E) -> bool + Send + Sync + 'static) -> Self {
        Proxy(Arc::new(send))
    }

    pub fn send_event(&self, event: E) -> Result<(), Closed> {
        if (self.0)(event) { Ok(()) } else { Err(Closed) }
    }
}

impl<E: Send + 'static> From<EventLoopProxy<E>> for Proxy<E> {
    fn from(proxy: EventLoopProxy<E>) -> Self {
        Proxy::new(proxy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn events_are_wrapped_on_the_way() {
        #[derive(Debug, PartialEq)]
        enum Outer {
            Inner(u32),
        }
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink = got.clone();
        let outer = Proxy::from_fn(move |e: Outer| {
            sink.lock().unwrap().push(e);
            true
        });
        // What `mapped` does, without an event loop.
        let inner: Proxy<u32> = Proxy::from_fn(move |n| outer.send_event(Outer::Inner(n)).is_ok());
        let copy = inner.clone();
        std::thread::spawn(move || copy.send_event(7)).join().unwrap().unwrap();
        assert_eq!(*got.lock().unwrap(), [Outer::Inner(7)]);
        let closed: Proxy<u32> = Proxy::from_fn(|_| false);
        assert_eq!(closed.send_event(1), Err(Closed));
    }
}
