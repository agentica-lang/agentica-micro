//! The `Screen` of `Canvas` in a page: the frame that waits for the next
//! refresh, the last one, which stays, and the events.

use std::cell::RefCell;

use micro_canvas::canvas::Screen;
use micro_canvas::event::{Event, Events};
use micro_canvas::frame::Frame;
use micro_canvas::gpu::{Area, Turn};

pub struct Window(RefCell<State>);

struct State {
    area: Area,
    next: Option<Frame>,
    last: Option<Frame>,
    events: Events,
}

impl Window {
    /// The sides are in the pixels of CSS, with `density` of the screen in each.
    pub fn new(dp: [f32; 2], density: f32) -> Self {
        let turn = Turn::None;
        Self(RefCell::new(State {
            area: Area { dp, density, turn },
            next: None,
            last: None,
            events: Events::new(),
        }))
    }

    pub fn resize(&self, dp: [f32; 2], density: f32) {
        let mut state = self.0.borrow_mut();
        if state.area.dp != dp {
            state.events.resize();
        }
        state.area.dp = dp;
        state.area.density = density;
    }

    /// Whether `show` has a new frame.
    pub fn waits(&self) -> bool {
        self.0.borrow().next.is_some()
    }

    /// Gives `draw` the frame that waits, or the last one again.
    pub fn show(&self, draw: impl FnOnce(&Frame, Area)) {
        let state = &mut *self.0.borrow_mut();
        if state.next.is_some() {
            state.last = state.next.take();
        }
        if let Some(frame) = &state.last {
            draw(frame, state.area);
        }
    }
}

impl Screen for Window {
    type Scene = ();

    fn size(&self) -> (f32, f32) {
        self.0.borrow().area.dp.into()
    }

    fn full_size(&self) -> (f32, f32) {
        self.size()
    }

    fn present(&self, frame: Frame) -> Option<Frame> {
        let next = &mut self.0.borrow_mut().next;
        if next.is_some() {
            return Some(frame);
        }
        *next = Some(frame);
        None
    }

    fn frame_taken(&self) -> bool {
        !self.waits()
    }

    fn has_event(&self) -> bool {
        !self.0.borrow().events.is_empty()
    }

    fn pop(&self) -> Option<Event> {
        self.0.borrow_mut().events.pop()
    }
}
