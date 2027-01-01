//! The `Screen` of `Canvas` in a page: the frame that waits for the next
//! refresh, the last one, which stays, and the events.

use std::cell::RefCell;

use micro_canvas::canvas::Screen;
use micro_canvas::event::{Event, Events};
use micro_canvas::fingers::{Fingers, Touch};
use micro_canvas::gpu::{Area, Turn};
use micro_canvas::scene::{Drawn, Frame};

pub struct Window(RefCell<State>);

struct State {
    area: Area,
    next: Option<Frame>,
    last: Option<Frame>,
    events: Events,
    fingers: Fingers,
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
            fingers: Fingers::default(),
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

    /// Whether the program hears of it.
    pub fn touch(&self, touch: Touch, pointer: i32, x: f32, y: f32) -> bool {
        let state = &mut *self.0.borrow_mut();
        let told = state.fingers.told(touch, pointer.into(), x, y);
        let heard = !told.is_empty();
        for event in told {
            state.events.push(event);
        }
        heard
    }

    /// Ends every finger still down, as when Android hides an app.
    pub fn hide(&self) {
        let state = &mut *self.0.borrow_mut();
        for event in state.fingers.taken() {
            state.events.push(event);
        }
    }

    pub fn push(&self, event: Event) {
        self.0.borrow_mut().events.push(event);
    }

    /// `false` when its end did not fit.
    pub fn push_text(&self, text: &str) -> bool {
        self.0.borrow_mut().events.push_text(text)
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
    type Scene = Drawn;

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
