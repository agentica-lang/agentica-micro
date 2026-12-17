//! What the VM thread and the UI thread share: frames one way, input the
//! other.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Input the program has not read. Past this the oldest move is dropped, or
/// the oldest event when there is no move.
const MAX_EVENTS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Down(f32, f32),
    Move(f32, f32),
    Up(f32, f32),
    Back,
}

/// A presented frame in the words `canvas` writes and `Frame.java` reads.
pub type Frame = Arc<Vec<u32>>;

#[derive(Debug, PartialEq)]
pub enum Taken {
    Frame(Frame),
    Nothing,
    /// The program is over: the activity closes.
    Ended,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Running,
    /// The program failed and its diagnostic is on the screen.
    Failed,
    Ended,
}

pub struct Surface {
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    size: (f32, f32),
    events: VecDeque<Event>,
    /// Presented and not taken yet.
    next: Option<Frame>,
    last: Option<Frame>,
    paused: bool,
    phase: Phase,
}

impl State {
    fn show(&mut self, frame: Vec<u32>) {
        let frame = Arc::new(frame);
        self.last = Some(Arc::clone(&frame));
        self.next = Some(frame);
    }
}

impl Default for Surface {
    fn default() -> Self {
        Self::new()
    }
}

impl Surface {
    pub const fn new() -> Self {
        Self {
            state: Mutex::new(State {
                size: (0.0, 0.0),
                events: VecDeque::new(),
                next: None,
                last: None,
                paused: false,
                phase: Phase::Idle,
            }),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Claims the surface for a new run. `false` when a program still runs
    /// (the activity was made again): its last frame is shown once more.
    pub fn begin(&self) -> bool {
        let mut state = self.lock();
        if state.phase == Phase::Running {
            if state.next.is_none() {
                state.next = state.last.clone();
            }
            return false;
        }
        state.events.clear();
        state.next = None;
        state.last = None;
        state.phase = Phase::Running;
        true
    }

    pub fn end(&self) {
        self.lock().phase = Phase::Ended;
    }

    /// Leaves `frame` on the screen until the user goes back.
    pub fn fail(&self, frame: Vec<u32>) {
        let mut state = self.lock();
        state.show(frame);
        state.phase = Phase::Failed;
    }

    pub fn resize(&self, width: f32, height: f32) {
        self.lock().size = (width, height);
        self.changed.notify_all();
    }

    pub fn size(&self) -> (f32, f32) {
        self.lock().size
    }

    pub fn push(&self, event: Event) {
        let mut state = self.lock();
        if state.phase == Phase::Failed && event == Event::Back {
            state.phase = Phase::Ended;
        }
        state.events.push_back(event);
        if state.events.len() > MAX_EVENTS {
            let is_move = |event: &Event| matches!(event, Event::Move(..));
            let oldest = state.events.iter().position(is_move).unwrap_or(0);
            state.events.remove(oldest);
        }
    }

    pub fn pop(&self) -> Option<Event> {
        self.lock().events.pop_front()
    }

    pub fn pause(&self, paused: bool) {
        self.lock().paused = paused;
        self.changed.notify_all();
    }

    pub fn present(&self, frame: Vec<u32>) {
        self.lock().show(frame);
    }

    pub fn take(&self) -> Taken {
        let mut state = self.lock();
        let Some(frame) = state.next.take() else {
            return match state.phase {
                Phase::Ended => Taken::Ended,
                _ => Taken::Nothing,
            };
        };
        self.changed.notify_all();
        Taken::Frame(frame)
    }

    pub fn frame_taken(&self) -> bool {
        self.lock().next.is_none()
    }

    /// Blocks while the app is hidden or has no size yet.
    pub fn wait_visible(&self) {
        let hidden = |state: &mut State| state.paused || state.size.0 <= 0.0;
        drop(
            self.changed
                .wait_while(self.lock(), hidden)
                .unwrap_or_else(PoisonError::into_inner),
        );
    }

    /// Blocks until `limit` is up or, when `for_frame`, the frame is taken.
    pub fn wait(&self, limit: Option<Duration>, for_frame: bool) {
        let waiting = |state: &mut State| !for_frame || state.next.is_some();
        match limit {
            Some(limit) => drop(self.changed.wait_timeout_while(self.lock(), limit, waiting)),
            None => drop(self.changed.wait_while(self.lock(), waiting)),
        }
    }
}
