//! What the threads of the program share with the renderer and the main thread:
//! frames one way, touches the other, and whether the app is hidden.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use micro_canvas::canvas::{Screen, Wish};
use micro_canvas::event::{Event, Events};
use micro_canvas::fingers::{Fingers, Touch};
use micro_canvas::scene::{Drawn, Frame};
use micro_hosted::threads::Wake;
use micro_vulkan::Frames;

const REFUSED: &str = "ios: a frame is not shown, as Vulkan refused it";

pub struct Window {
    log: fn(&str),
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    size: (f32, f32),
    events: Events,
    fingers: Fingers,
    /// Presented and not taken yet.
    next: Option<Arc<Frame>>,
    /// The one that the renderer took last.
    last: Option<Arc<Frame>>,
    refused: bool,
    hidden: bool,
    ended: bool,
}

impl State {
    fn waits(&self, frame: &Arc<Frame>) -> bool {
        self.next
            .as_ref()
            .is_some_and(|next| Arc::ptr_eq(next, frame))
    }
}

impl Window {
    /// The sides are in points.
    pub fn new(size: (f32, f32), log: fn(&str)) -> Self {
        let window = Self {
            log,
            state: Mutex::new(State {
                size,
                ..State::default()
            }),
            changed: Condvar::new(),
        };
        // On Apple the first use of the two takes memory: here no VM pays it.
        window.notify();
        window
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn touch(&self, touch: Touch, pointer: i64, x: f32, y: f32) {
        let state = &mut *self.lock();
        for event in state.fingers.told(touch, pointer, x, y) {
            state.events.push(event);
        }
        self.changed.notify_all();
    }

    /// The view has another size, which the program hears of once, however often
    /// it changed. Fingers stay down. `false` when it is the same.
    pub fn resize(&self, size: (f32, f32)) -> bool {
        let state = &mut *self.lock();
        if state.size == size {
            return false;
        }
        state.size = size;
        state.events.resize();
        self.changed.notify_all();
        true
    }

    /// The app goes to the background, where iOS ends all touches, or comes
    /// back.
    pub fn hide(&self, hidden: bool) {
        let state = &mut *self.lock();
        state.hidden = hidden;
        if hidden {
            for event in state.fingers.taken() {
                state.events.push(event);
            }
        }
        self.changed.notify_all();
    }

    pub fn hidden(&self) -> bool {
        self.lock().hidden
    }

    /// The `Wake` of a VM has changed, which a wait looks at with the lock held.
    pub fn notify(&self) {
        drop(self.lock());
        self.changed.notify_all();
    }

    /// Blocks while the app is hidden.
    pub fn wait_visible(&self) {
        self.wait_visible_until(|| false);
    }

    /// Blocks while the app is hidden, or until `stopped`.
    pub fn wait_visible_until(&self, stopped: impl Fn() -> bool) {
        drop(
            self.changed
                .wait_while(self.lock(), |state| state.hidden && !stopped())
                .unwrap_or_else(PoisonError::into_inner),
        );
    }

    /// The program is over: its last frame stays.
    pub fn end(&self) {
        self.lock().ended = true;
    }

    /// As `ended`, also when its last frame waits for a renderer.
    pub fn over(&self) -> bool {
        self.lock().ended
    }

    /// Blocks until `limit` is up, the wish comes true or `link` has news.
    pub fn wait(&self, limit: Duration, wish: Option<Wish>, link: &Wake) {
        let waiting = |state: &mut State| {
            let wished = wish.is_some_and(|wish| {
                wish.frame && state.next.is_none()
                    || wish.event.is_some() && !state.events.is_empty()
            });
            !wished && !link.has_news()
        };
        drop(
            self.changed
                .wait_timeout_while(self.lock(), limit, waiting)
                .unwrap_or_else(PoisonError::into_inner),
        );
        link.received();
    }
}

impl Screen for Window {
    type Scene = Drawn;

    fn size(&self) -> (f32, f32) {
        self.lock().size
    }

    fn full_size(&self) -> (f32, f32) {
        self.lock().size
    }

    fn present(&self, frame: Frame) -> Option<Frame> {
        let next = &mut self.lock().next;
        if next.is_some() {
            return Some(frame);
        }
        *next = Some(Arc::new(frame));
        None
    }

    fn frame_taken(&self) -> bool {
        self.lock().next.is_none()
    }

    fn has_event(&self) -> bool {
        !self.lock().events.is_empty()
    }

    fn pop(&self) -> Option<Event> {
        self.lock().events.pop()
    }
}

impl Frames for Window {
    fn size(&self) -> (f32, f32) {
        self.lock().size
    }

    fn peek(&self) -> Option<Arc<Frame>> {
        self.lock().next.clone()
    }

    fn take_matching(&self, frame: &Arc<Frame>) -> Option<Arc<Frame>> {
        let mut state = self.lock();
        if !state.waits(frame) {
            return None;
        }
        state.last = state.next.take();
        self.changed.notify_all();
        state.last.clone()
    }

    /// Drops it, as there is no other painter.
    fn refuse(&self, frame: &Arc<Frame>) {
        let mut state = self.lock();
        if !state.waits(frame) {
            return;
        }
        state.next = None;
        let first = !std::mem::replace(&mut state.refused, true);
        drop(state);
        self.changed.notify_all();
        if first {
            (self.log)(REFUSED);
        }
    }

    fn show_again(&self) {
        let state = &mut *self.lock();
        if state.next.is_none() {
            state.next.clone_from(&state.last);
        }
    }

    fn ended(&self) -> bool {
        let state = self.lock();
        state.ended && state.next.is_none()
    }

    fn presented(&self) {}

    fn wait_front(&self, _: Duration) {}

    fn only_vulkan(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    use super::*;

    #[test]
    fn a_new_size_is_told_once_and_a_finger_stays_down() {
        use Event::{Down, Resize, Up};
        let window = Window::new((390.0, 844.0), |_| {});
        window.touch(Touch::Down, 1, 1.0, 2.0);
        assert!(!window.resize((390.0, 844.0)));
        assert_eq!(window.pop(), Some(Down(0, 1.0, 2.0)));
        assert_eq!(window.pop(), None);
        // While it is hidden, iOS turns it for its pictures of the app.
        window.hide(true);
        for size in [(844.0, 390.0), (390.0, 844.0), (844.0, 390.0)] {
            assert!(window.resize(size));
            assert_eq!((Screen::size(&window), window.full_size()), (size, size));
        }
        window.hide(false);
        assert_eq!(window.pop(), Some(Resize));
        assert_eq!(window.pop(), Some(Up(0, -1.0, -1.0)));
        window.touch(Touch::Down, 1, 800.0, 2.0);
        window.resize((390.0, 844.0));
        window.touch(Touch::Up, 1, 1.0, 800.0);
        let told = [Resize, Down(0, 800.0, 2.0), Up(0, 1.0, 800.0)];
        assert_eq!(told.map(Some), [window.pop(), window.pop(), window.pop()]);
        assert_eq!(window.pop(), None);
    }

    #[test]
    fn a_refused_frame_is_dropped_and_the_log_has_it_once() {
        static LINES: AtomicU32 = AtomicU32::new(0);
        let window = Window::new((1.0, 1.0), |_| {
            LINES.fetch_add(1, Relaxed);
        });
        let present = |color| {
            assert_eq!(window.present(Frame::from(vec![1, color])), None);
            window.peek().unwrap()
        };
        let shown = present(1);
        window.take_matching(&shown).unwrap();
        for color in [2, 3] {
            let refused = present(color);
            window.refuse(&refused);
            assert!(window.frame_taken());
            assert_eq!(window.take_matching(&refused), None);
        }
        assert_eq!(LINES.load(Relaxed), 1);
        // The last one of the renderer, and not in the place of one that waits.
        window.show_again();
        assert!(Arc::ptr_eq(&window.peek().unwrap(), &shown));
        window.end();
        assert!(!window.ended());
        window.take_matching(&shown).unwrap();
        assert!(window.ended());
        // As a renderer that gives up does.
        window.show_again();
        assert!(window.over() && !window.ended());
        window.take_matching(&shown).unwrap();
        let next = present(4);
        window.show_again();
        window.refuse(&shown);
        assert!(Arc::ptr_eq(&window.peek().unwrap(), &next));
    }
}
