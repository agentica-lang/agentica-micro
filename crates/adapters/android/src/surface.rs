//! What the VM thread and the UI thread share: frames one way, input the
//! other.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use micro_hosted::threads::Wake;

use crate::image::Image;
use crate::scene::Drawn;

/// Input the program has not read. Past this the oldest move is dropped, or
/// the oldest touch or back. Typed input goes last, the newest first, so
/// what stays is what was typed up to there.
const MAX_EVENTS: usize = 256;

/// The most bytes of one text event: a longer text is several events.
pub const MAX_TEXT: usize = 4096;

/// The most bytes taken from one text, such as a paste.
pub const MAX_PASTE: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The `Int` is the pointer id Android gives the finger; every
    /// finger down comes, from its `Down` to its `Up`. A touch taken
    /// away ends every finger still down with `Up(id, -1.0, -1.0)`.
    Down(i32, f32, f32),
    Move(i32, f32, f32),
    Up(i32, f32, f32),
    Back,
    Text(String),
    /// So many presses in a row; the program reads them one by one.
    Backspace(u32),
    Enter,
    /// The size is another one. Kept apart from the queue, so it is never
    /// dropped and comes once however often the size changed.
    Resize,
    Widget(Widget),
    /// A sensor reading: the kind is 0 for the accelerometer and 1 for
    /// the gyroscope, then the three axes as the phone gives them. Only
    /// the newest reading of each kind is kept (see `queue`).
    Sensor(i32, f32, f32, f32),
}

/// The use of a widget: the version of its tree, its number there, the
/// number of the value it sends (0 for a press), the value, and the text of
/// a field.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Widget {
    pub tree: i32,
    pub number: i32,
    pub serial: i32,
    pub value: i32,
    pub text: String,
}

impl Event {
    fn is_typed(&self) -> bool {
        matches!(self, Self::Text(_) | Self::Backspace(_) | Self::Enter)
    }
}

/// The words `canvas` writes and `Frame.java` reads, and the images they
/// name. Only Vulkan draws the scene, under the shapes.
#[derive(Debug, Default, PartialEq)]
pub struct Frame {
    pub words: Vec<u32>,
    pub images: BTreeMap<u32, Arc<Image>>,
    pub scene: Option<Drawn>,
}

impl Frame {
    pub fn clear(&mut self) {
        self.words.clear();
        self.images.clear();
        self.scene = None;
    }
}

impl From<Vec<u32>> for Frame {
    fn from(words: Vec<u32>) -> Self {
        Self {
            words,
            ..Self::default()
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Taken {
    Frame(Arc<Frame>),
    Nothing,
    /// The program is over: the activity closes.
    Ended,
}

/// What ends a wait of the VM thread.
#[derive(Clone, Copy)]
pub struct Wish {
    /// No frame waits to be taken.
    pub frame: bool,
    /// There is an event to read, or it is this late.
    pub event: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Running,
    /// The program failed and its diagnostic is on the screen.
    Failed,
    Ended,
}

/// What the user sees. The view that Java draws lies over the surface of
/// Vulkan, and is clear while that one has the frames. It looks once a
/// refresh (`vulkan_in_front`), and what it draws is on the screen up to two
/// looks later: with less, a frame next to a change is never seen, or comes
/// before the one ahead of it.
#[derive(Clone, Copy, PartialEq)]
enum Front {
    /// Java took a frame that Vulkan refused, and its view does not show it
    /// yet: a slow one takes many looks, so Java says when (`painted`).
    Painting,
    /// So many looks since Java took its last frame.
    Java(u8),
    /// Vulkan has a frame, and the view is clear from the first of so many
    /// looks that are left.
    Leaving(u8),
    Vulkan,
}

const LOOKS: u8 = 2;

/// The longest that Vulkan waits for Java to paint a frame. The view may never
/// paint it, as when it is no more on the screen.
const PAINTING: Duration = Duration::from_secs(1);

pub struct Surface {
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    size: (f32, f32),
    /// The height with the keyboard closed.
    full: f32,
    /// The run had a size.
    sized: bool,
    /// The program has not heard of the size.
    resized: bool,
    events: VecDeque<Event>,
    /// Presented and not taken yet.
    next: Option<Arc<Frame>>,
    /// Vulkan left `next` to Java, which takes it after so many looks.
    refused: Option<u8>,
    last: Option<Arc<Frame>>,
    /// The one that Java shows: its images are asked for when it is drawn.
    shown: Option<Arc<Frame>>,
    front: Front,
    paused: bool,
    phase: Phase,
    session: u64,
    news: BTreeSet<u64>,
    /// What the program asked for last.
    keyboard: bool,
    /// The UI thread has not heard of it.
    keyboard_asked: bool,
}

impl State {
    fn has_event(&self) -> bool {
        self.resized || !self.events.is_empty()
    }

    fn ask_keyboard(&mut self, open: bool) {
        self.keyboard = open;
        self.keyboard_asked = true;
    }

    /// `false` when it was the typed input that did not fit.
    fn queue(&mut self, event: Event) -> bool {
        // A sensor reading replaces the last unread one of its kind: at
        // the rate they come, only the newest one is worth reading, and
        // the queue stays short however long the program does not read.
        if let Event::Sensor(kind, ..) = &event {
            let kind = *kind;
            self.events.retain(|queued| match queued {
                Event::Sensor(other, ..) => *other != kind,
                _ => true,
            });
        }
        match (self.events.back_mut(), &event) {
            (Some(Event::Text(last)), Event::Text(more)) if last.len() + more.len() <= MAX_TEXT => {
                last.push_str(more);
                return true;
            }
            (Some(Event::Backspace(last)), Event::Backspace(more)) => {
                *last = last.saturating_add(*more);
                return true;
            }
            // Only the last value of a widget counts.
            (Some(Event::Widget(last)), Event::Widget(more))
                if last.serial > 0
                    && more.serial > 0
                    && (last.tree, last.number) == (more.tree, more.number) =>
            {
                last.clone_from(more);
                return true;
            }
            _ => self.events.push_back(event),
        }
        if self.events.len() <= MAX_EVENTS {
            return true;
        }
        let find = |drops: fn(&Event) -> bool| self.events.iter().position(drops);
        let oldest = find(|event| matches!(event, Event::Move(..)))
            .or(find(|event| matches!(event, Event::Sensor(..))))
            .or(find(|event| !event.is_typed()));
        self.events.remove(oldest.unwrap_or(MAX_EVENTS));
        oldest.is_some()
    }

    fn show(&mut self, frame: Frame) {
        let frame = Arc::new(frame);
        self.last = Some(Arc::clone(&frame));
        self.next = Some(frame);
        self.refused = None;
    }

    fn show_again(&mut self) {
        if self.next.is_none() {
            self.next = self.last.clone();
            self.refused = None;
        }
    }

    /// A hidden app may never paint the frame.
    fn waits_for_java(&self) -> bool {
        self.front == Front::Painting && !self.paused
    }

    /// The frame before the next one of Vulkan is not on the screen yet.
    fn unseen(&self) -> bool {
        match self.front {
            Front::Painting | Front::Vulkan => false,
            Front::Java(looks) => looks < LOOKS,
            Front::Leaving(_) => true,
        }
    }

    fn vulkan_in_front(&mut self) {
        self.front = Front::Vulkan;
        self.shown = None;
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
                full: 0.0,
                sized: false,
                resized: false,
                events: VecDeque::new(),
                next: None,
                refused: None,
                last: None,
                shown: None,
                front: Front::Java(0),
                paused: false,
                phase: Phase::Idle,
                session: 0,
                news: BTreeSet::new(),
                keyboard: false,
                keyboard_asked: false,
            }),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Claims the surface for a new run. `false` when a program still runs
    /// (the activity was made again): its last frame is shown once more,
    /// and the keyboard if it was open.
    pub fn begin(&self, session: u64) -> bool {
        let mut state = self.lock();
        if state.phase == Phase::Running {
            state.show_again();
            state.keyboard_asked |= state.keyboard;
            return false;
        }
        state.size = (0.0, 0.0);
        state.full = 0.0;
        state.sized = false;
        state.resized = false;
        state.events.clear();
        state.next = None;
        state.last = None;
        state.shown = None;
        state.front = Front::Java(0);
        state.keyboard = false;
        state.keyboard_asked = false;
        state.phase = Phase::Running;
        state.session = session;
        state.news.clear();
        true
    }

    pub fn net_news(&self, session: u64, id: u64) {
        let mut state = self.lock();
        if state.session == session && state.phase == Phase::Running {
            state.news.insert(id);
            self.changed.notify_all();
        }
    }

    pub fn net_ready(&self) -> Option<u64> {
        self.lock().news.pop_first()
    }

    pub fn has_news(&self) -> bool {
        !self.lock().news.is_empty()
    }

    pub fn end(&self) {
        self.lock().phase = Phase::Ended;
    }

    /// Leaves `frame` on the screen until the user goes back.
    pub fn fail(&self, frame: Vec<u32>) {
        let mut state = self.lock();
        state.show(frame.into());
        state.ask_keyboard(false);
        state.phase = Phase::Failed;
    }

    pub fn resize(&self, width: f32, height: f32, full: f32) {
        let mut state = self.lock();
        // A run starts once there is a size, so the first one is no news.
        state.resized |= state.sized && state.size != (width, height);
        state.sized |= width > 0.0;
        state.size = (width, height);
        state.full = full;
        drop(state);
        self.changed.notify_all();
    }

    pub fn size(&self) -> (f32, f32) {
        self.lock().size
    }

    /// The size with the keyboard closed.
    pub fn full_size(&self) -> (f32, f32) {
        let state = self.lock();
        (state.size.0, state.full)
    }

    pub fn push(&self, event: Event) {
        let mut state = self.lock();
        if state.phase == Phase::Failed && event == Event::Back {
            state.phase = Phase::Ended;
        }
        state.queue(event);
        drop(state);
        self.changed.notify_all();
    }

    /// Queues a sensor reading (see `Event::Sensor`); while the program
    /// is not running or is paused it goes nowhere, so a paused app
    /// reads nothing stale when it runs again.
    pub fn push_sensor(&self, kind: i32, x: f32, y: f32, z: f32) {
        if !(0..=1).contains(&kind) {
            return;
        }
        let mut state = self.lock();
        if state.phase != Phase::Running || state.paused {
            return;
        }
        state.queue(Event::Sensor(kind, x, y, z));
        drop(state);
        self.changed.notify_all();
    }

    /// Queues what was typed or pasted; a line break and any other control
    /// character is a space. `false` when its end did not fit.
    pub fn push_text(&self, text: &str) -> bool {
        let clean = |c: char| if c.is_control() { ' ' } else { c };
        let taken = text.floor_char_boundary(MAX_PASTE);
        let mut rest = &text[..taken];
        let mut state = self.lock();
        self.changed.notify_all();
        while !rest.is_empty() {
            let (part, after) = rest.split_at(rest.floor_char_boundary(MAX_TEXT));
            if !state.queue(Event::Text(part.chars().map(clean).collect())) {
                return false;
            }
            rest = after;
        }
        taken == text.len()
    }

    /// Shows or hides the phone's keyboard.
    pub fn ask_keyboard(&self, open: bool) {
        self.lock().ask_keyboard(open);
    }

    /// What the program asked of the keyboard since the last call.
    pub fn keyboard_asked(&self) -> Option<bool> {
        let mut state = self.lock();
        std::mem::take(&mut state.keyboard_asked).then_some(state.keyboard)
    }

    pub fn pop(&self) -> Option<Event> {
        let mut state = self.lock();
        if std::mem::take(&mut state.resized) {
            return Some(Event::Resize);
        }
        if let Some(Event::Backspace(count @ 2..)) = state.events.front_mut() {
            *count -= 1;
            return Some(Event::Backspace(1));
        }
        state.events.pop_front()
    }

    pub fn pause(&self, paused: bool) {
        let mut state = self.lock();
        state.paused = paused;
        // A paused app must not meet the readings queued before it was
        // paused when it resumes: they are stale by then.
        if paused {
            state
                .events
                .retain(|event| !matches!(event, Event::Sensor(..)));
        }
        drop(state);
        self.changed.notify_all();
    }

    /// Leaves the frame for the UI thread, or gives it back while another
    /// one waits to be taken.
    pub fn present(&self, frame: Frame) -> Option<Frame> {
        let mut state = self.lock();
        if state.next.is_some() {
            return Some(frame);
        }
        state.show(frame);
        None
    }

    /// Leaves the last frame to be taken once more, unless another one waits.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn show_again(&self) {
        self.lock().show_again();
    }

    /// The frame that was presented last in this run.
    pub fn last(&self) -> Option<Arc<Frame>> {
        self.lock().last.clone()
    }

    /// The frame waiting to be taken by Vulkan, without taking it. The
    /// renderer looks before it takes: a frame it cannot draw is left to
    /// Java (`refuse`), and then there is none here until Java has it.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn peek(&self) -> Option<Arc<Frame>> {
        let state = self.lock();
        state.next.clone().filter(|_| state.refused.is_none())
    }

    /// Leaves the frame that `peek` showed to Java, this one alone.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn refuse(&self, frame: &Arc<Frame>) {
        let mut state = self.lock();
        let is_it = |next: &Arc<Frame>| Arc::ptr_eq(next, frame);
        if state.next.as_ref().is_some_and(is_it) {
            state.refused = Some((state.front == Front::Vulkan).into());
        }
    }

    /// Vulkan has presented a frame.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn presented(&self) {
        let mut state = self.lock();
        if matches!(state.front, Front::Painting | Front::Java(_)) {
            state.front = Front::Leaving(LOOKS + 1);
        }
    }

    /// Whether Java has to say when its view shows the frame that it took.
    pub fn painting(&self) -> bool {
        self.lock().front == Front::Painting
    }

    /// The view of Java shows the frame from the next refresh.
    pub fn painted(&self) {
        let mut state = self.lock();
        if state.front == Front::Painting {
            state.front = Front::Java(LOOKS - 1);
        }
    }

    /// Whether the last frames were of Vulkan, and no view of Java is over them.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn is_vulkan_in_front(&self) -> bool {
        self.lock().front == Front::Vulkan
    }

    /// Whether the view of Java has to be clear. It asks once a refresh.
    pub fn vulkan_in_front(&self) -> bool {
        let mut state = self.lock();
        match state.front {
            Front::Painting => false,
            Front::Java(looks) => {
                state.front = Front::Java(LOOKS.min(looks + 1));
                self.changed.notify_all();
                false
            }
            Front::Leaving(looks @ 2..) => {
                state.front = Front::Leaving(looks - 1);
                true
            }
            Front::Leaving(_) => {
                state.vulkan_in_front();
                self.changed.notify_all();
                true
            }
            Front::Vulkan => true,
        }
    }

    /// Blocks until the user saw the frame before the next one of Vulkan,
    /// where one of the two is next to a frame of Java. A hidden app does not
    /// look, so `limit` ends it too. A frame that Java still paints has a limit
    /// of its own, as it would come after the one of Vulkan.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn wait_front(&self, limit: Duration) {
        let waited = self
            .changed
            .wait_timeout_while(self.lock(), PAINTING, |state| state.waits_for_java());
        let (state, _) = waited.unwrap_or_else(PoisonError::into_inner);
        let waited = self
            .changed
            .wait_timeout_while(state, limit, |state| state.unseen());
        drop(waited);
    }

    /// The surface of Vulkan goes away: ends the waits for the view of Java, as
    /// the thread that paints it then waits for Vulkan.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn vulkan_leaves(&self) {
        self.lock().front = Front::Java(LOOKS);
        self.changed.notify_all();
    }

    /// The surface of Vulkan went away.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn vulkan_gone(&self) {
        self.lock().front = Front::Java(0);
    }

    /// Takes the frame `peek` showed, if it is still waiting.
    /// `None` when another one replaced it (the run restarted
    /// or failed): the caller looks again instead of drawing a
    /// frame it did not decode.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn take_matching(&self, frame: &Arc<Frame>) -> Option<Arc<Frame>> {
        let mut state = self.lock();
        let waiting = state.next.as_ref()?;
        if !Arc::ptr_eq(waiting, frame) {
            return None;
        }
        let frame = state.next.take()?;
        self.changed.notify_all();
        Some(frame)
    }

    /// Whether the program is over and its last frame was taken. Unlike
    /// `take_for_java`, it leaves alone a frame that came since the
    /// caller looked.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn ended(&self) -> bool {
        let state = self.lock();
        state.phase == Phase::Ended && state.next.is_none()
    }

    fn take_from(state: &mut State, events: &[Event]) -> Taken {
        let Some(frame) = state.next.take() else {
            if state.phase != Phase::Ended {
                return Taken::Nothing;
            }
            // The process may outlive the activity.
            state.last = None;
            state.shown = None;
            return Taken::Ended;
        };
        for event in events {
            let event = event.clone();
            if state.phase == Phase::Failed && event == Event::Back {
                state.phase = Phase::Ended;
            }
            state.queue(event);
        }
        state.refused = None;
        // Java draws the last one again when there are no words.
        if !frame.words.is_empty() {
            state.shown = Some(Arc::clone(&frame));
        }
        Taken::Frame(frame)
    }

    /// The next frame for Java. `vulkan` says whether the renderer is on, and
    /// so has the frames that it did not refuse, and whether it will be once it
    /// has a window: then a frame with meshes, which Java does not draw, is
    /// taken and dropped, and `show_again` brings the last one back. Both are
    /// asked under the lock, as `show_again` comes after the renderer is on.
    pub fn take_for_java(&self, vulkan: impl FnOnce() -> (bool, bool)) -> Taken {
        let mut state = self.lock();
        let (active, wanted) = vulkan();
        if active {
            match state.refused {
                Some(0) => {}
                Some(looks) => {
                    state.refused = Some(looks - 1);
                    return Taken::Nothing;
                }
                None => return Taken::Nothing,
            }
        }
        let taken = Self::take_from(&mut state, &[]);
        if let Taken::Frame(frame) = &taken {
            self.changed.notify_all();
            if wanted && !active && frame.scene.is_some() {
                return Taken::Nothing;
            }
            if !frame.words.is_empty() {
                state.front = if active {
                    Front::Painting
                } else {
                    Front::Java(0)
                };
            }
        }
        taken
    }

    #[cfg(test)]
    fn take_with(&self, events: &[Event]) -> Taken {
        let mut state = self.lock();
        let taken = Self::take_from(&mut state, events);
        if matches!(taken, Taken::Frame(_)) {
            self.changed.notify_all();
        }
        taken
    }

    #[cfg(test)]
    pub fn take(&self) -> Taken {
        self.take_with(&[])
    }

    /// Takes the waiting frame and queues `events` with it, in one
    /// lock. Taking the frame is what releases a program parked in
    /// `present`; queueing apart from the take races its next read.
    /// With no frame waiting, nothing is queued.
    #[cfg(test)]
    pub fn take_answering(&self, events: &[Event]) -> Taken {
        self.take_with(events)
    }

    /// An image of the frame that Java shows.
    pub fn image(&self, id: u32) -> Option<Arc<Image>> {
        self.lock().shown.as_ref()?.images.get(&id).cloned()
    }

    pub fn frame_taken(&self) -> bool {
        self.lock().next.is_none()
    }

    pub fn notify(&self) {
        drop(self.lock());
        self.changed.notify_all();
    }

    /// Blocks while the app is hidden or has no size yet.
    pub fn wait_visible(&self) {
        self.wait_visible_until(|| false);
    }

    /// Blocks while the app is hidden or has no size yet, or until `stopped`.
    pub fn wait_visible_until(&self, stopped: impl Fn() -> bool) {
        let hidden = |state: &mut State| (state.paused || state.size.0 <= 0.0) && !stopped();
        drop(
            self.changed
                .wait_while(self.lock(), hidden)
                .unwrap_or_else(PoisonError::into_inner),
        );
    }

    pub fn has_event(&self) -> bool {
        self.lock().has_event()
    }

    /// Blocks until `limit` is up or the wish comes true.
    pub fn wait(
        &self,
        limit: Option<Duration>,
        wish: Option<Wish>,
        net: bool,
        link: Option<&Wake>,
    ) {
        let event = wish.and_then(|wish| wish.event);
        let waiting = |state: &mut State| {
            let taken = wish.is_some_and(|wish| wish.frame) && state.next.is_none();
            let has_link = link.is_some_and(Wake::has_news);
            !taken
                && !(event.is_some() && state.has_event()
                    || net && !state.news.is_empty()
                    || has_link)
        };
        let due = event.map(|until| until.saturating_duration_since(Instant::now()));
        match limit.into_iter().chain(due).min() {
            Some(limit) => drop(self.changed.wait_timeout_while(self.lock(), limit, waiting)),
            None => drop(self.changed.wait_while(self.lock(), waiting)),
        }
        if let Some(wake) = link {
            wake.received();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sensor reading replaces the last unread one of its kind, and
    /// leaves the other kind and everything else where it was.
    #[test]
    fn a_sensor_reading_replaces_the_last_unread_one_of_its_kind() {
        let mut state = State {
            size: (0.0, 0.0),
            full: 0.0,
            sized: false,
            resized: false,
            events: VecDeque::new(),
            next: None,
            refused: None,
            last: None,
            shown: None,
            front: Front::Java(0),
            paused: false,
            phase: Phase::Running,
            session: 0,
            news: BTreeSet::new(),
            keyboard: false,
            keyboard_asked: false,
        };
        for event in [
            Event::Sensor(0, 1.0, 0.0, 0.0),
            Event::Text("x".into()),
            Event::Sensor(1, 2.0, 0.0, 0.0),
            Event::Sensor(0, 3.0, 0.0, 0.0),
        ] {
            assert!(state.queue(event));
        }
        assert_eq!(
            state.events.iter().collect::<Vec<_>>(),
            [
                &Event::Text("x".into()),
                &Event::Sensor(1, 2.0, 0.0, 0.0),
                &Event::Sensor(0, 3.0, 0.0, 0.0),
            ]
        );
    }

    /// Pausing drops the queued readings and takes no new ones; resuming
    /// takes them again, with nothing stale in between.
    #[test]
    fn pausing_drops_and_refuses_sensor_readings() {
        let surface = Surface::new();
        assert!(surface.begin(0));
        surface.push_sensor(0, 1.0, 2.0, 3.0);
        surface.pause(true);
        surface.push_sensor(0, 9.0, 9.0, 9.0);
        surface.pause(false);
        {
            let state = surface.lock();
            assert!(state.events.is_empty(), "{:?}", state.events);
        }
        surface.push_sensor(1, 4.0, 5.0, 6.0);
        let state = surface.lock();
        assert_eq!(
            state.events.iter().collect::<Vec<_>>(),
            [&Event::Sensor(1, 4.0, 5.0, 6.0)]
        );
    }

    /// A kind that is neither the accelerometer nor the gyroscope never
    /// reaches the queue, whatever the bridge calls it.
    #[test]
    fn peek_shows_without_taking_and_matching_takes_only_that_frame() {
        let surface = Surface::new();
        assert!(surface.begin(0));
        surface.present(Frame::from(vec![1, 2]));
        let seen = surface.peek().unwrap();
        assert!(Arc::ptr_eq(&surface.peek().unwrap(), &seen));
        assert!(!surface.frame_taken());
        // A failure replaces the waiting frame; the old one can no
        // longer be taken by matcher.
        surface.fail(vec![1, 3]);
        assert_eq!(surface.take_matching(&seen), None);
        let current = surface.peek().unwrap();
        let taken = surface.take_matching(&current).unwrap();
        assert!(Arc::ptr_eq(&taken, &current));
        assert!(surface.frame_taken());
        assert_eq!(surface.take_matching(&current), None);
    }

    #[test]
    fn a_frame_that_java_could_not_draw_is_there_again_for_the_renderer() {
        let surface = Surface::new();
        assert!(surface.begin(0));
        surface.show_again();
        assert!(surface.frame_taken());
        surface.present(Frame::from(vec![1, 2]));
        let first = surface.peek().unwrap();
        surface.take();
        surface.show_again();
        assert!(Arc::ptr_eq(&surface.peek().unwrap(), &first));
        surface.take_matching(&first).unwrap();
        // It does not take the place of one that waits.
        surface.present(Frame::from(vec![1, 3]));
        surface.show_again();
        assert_eq!(surface.peek().unwrap().words, [1, 3]);
    }

    #[test]
    fn java_takes_what_the_renderer_does_not_draw() {
        for (active, wanted, meshes, gets, waits) in [
            (false, false, false, true, false),
            (false, false, true, true, false),
            (false, true, false, true, false),
            (false, true, true, false, false),
            (true, true, false, false, true),
            (true, true, true, false, true),
        ] {
            let surface = Surface::new();
            assert!(surface.begin(0));
            surface.present(Frame {
                words: vec![1, 2],
                scene: meshes.then(Drawn::default),
                ..Frame::default()
            });
            let taken = surface.take_for_java(|| (active, wanted));
            let row = (active, wanted, meshes);
            assert_eq!(matches!(taken, Taken::Frame(_)), gets, "{row:?}");
            assert_eq!(!surface.frame_taken(), waits, "{row:?}");
        }
    }

    /// One frame that Vulkan refuses, among others, and what each side sees.
    #[test]
    fn a_refused_frame_goes_to_java_alone_and_each_one_is_seen() {
        let surface = Surface::new();
        let java = || surface.take_for_java(|| (true, true));
        let draw = |words: &[u32]| {
            surface.present(Frame::from(words.to_vec()));
            let frame = surface.peek().unwrap();
            surface.take_matching(&frame).unwrap();
            surface.presented();
        };
        let only_vulkan = || surface.is_vulkan_in_front() && surface.lock().shown.is_none();
        assert!(surface.begin(0));
        // The view of Java is there until Vulkan has a frame.
        assert!(!surface.vulkan_in_front());
        draw(&[1, 1]);
        assert!(!surface.is_vulkan_in_front(), "that view is still over it");
        assert_eq!([0; 3].map(|_| surface.vulkan_in_front()), [true; 3]);
        assert!(only_vulkan());

        surface.present(Frame::from(vec![1, 2]));
        let refused = surface.peek().unwrap();
        assert_eq!(java(), Taken::Nothing);
        surface.refuse(&refused);
        assert_eq!(surface.peek(), None);
        assert_eq!(java(), Taken::Nothing, "the one before was not seen yet");
        assert_eq!(java(), Taken::Frame(refused));
        assert!(!surface.vulkan_in_front());
        // The next one that Java takes does not wait.
        surface.present(Frame::from(vec![1, 3]));
        let refused = surface.peek().unwrap();
        surface.refuse(&refused);
        assert_eq!(java(), Taken::Frame(refused));
        // However long the view takes, Vulkan waits for it.
        assert_eq!([0; 9].map(|_| surface.vulkan_in_front()), [false; 9]);
        assert!(surface.painting());
        surface.painted();
        assert!(!surface.painting());
        assert!(surface.lock().front == Front::Java(LOOKS - 1));
        assert!(!surface.vulkan_in_front());
        assert!(surface.lock().front == Front::Java(LOOKS));
        draw(&[1, 4]);
        assert_eq!([0; 3].map(|_| surface.vulkan_in_front()), [true; 3]);
        assert!(only_vulkan());
        // What Java says late, after the wait had its limit, changes nothing.
        surface.painted();
        assert!(only_vulkan());

        // A refusal is for the frame that it saw.
        surface.present(Frame::from(vec![1, 5]));
        let old = surface.peek().unwrap();
        surface.fail(vec![1, 6]);
        surface.refuse(&old);
        assert_eq!(surface.peek().unwrap().words, [1, 6]);
    }

    #[test]
    fn a_pause_or_no_surface_ends_the_wait_for_the_view_of_java() {
        let surface = Surface::new();
        assert!(surface.begin(0));
        surface.present(Frame::from(vec![1, 2]));
        surface.refuse(&surface.peek().unwrap());
        assert!(matches!(
            surface.take_for_java(|| (true, true)),
            Taken::Frame(_)
        ));
        assert!(surface.lock().waits_for_java());
        surface.pause(true);
        assert!(!surface.lock().waits_for_java());
        surface.pause(false);
        assert!(surface.lock().waits_for_java());
        surface.vulkan_leaves();
        assert!(!surface.lock().waits_for_java() && !surface.lock().unseen());
    }

    #[test]
    fn a_run_has_ended_once_its_last_frame_is_taken() {
        let surface = Surface::new();
        assert!(surface.begin(0));
        assert!(!surface.ended());
        surface.present(Frame::from(vec![1, 2]));
        surface.end();
        assert!(!surface.ended());
        assert!(matches!(surface.take(), Taken::Frame(_)));
        assert!(surface.ended());
    }

    /// Answering a frame queues its events with the take, and a take
    /// with no frame queues nothing: the caller offers them again.
    #[test]
    fn answering_a_take_queues_only_with_a_frame() {
        let surface = Surface::new();
        assert!(surface.begin(0));
        assert_eq!(
            surface.take_answering(&[Event::Down(4, 5.0, 6.0)]),
            Taken::Nothing
        );
        assert_eq!(surface.pop(), None);
        surface.present(Frame::from(vec![1, 2]));
        assert!(matches!(
            surface.take_answering(&[Event::Down(4, 5.0, 6.0)]),
            Taken::Frame(_)
        ));
        assert_eq!(surface.pop(), Some(Event::Down(4, 5.0, 6.0)));
        assert_eq!(surface.pop(), None);
    }

    #[test]
    fn an_unknown_sensor_kind_is_refused() {
        let surface = Surface::new();
        assert!(surface.begin(0));
        for kind in [-1, 2, i32::MAX] {
            surface.push_sensor(kind, 1.0, 2.0, 3.0);
        }
        assert!(surface.lock().events.is_empty());
        surface.push_sensor(0, 1.0, 2.0, 3.0);
        surface.push_sensor(1, 4.0, 5.0, 6.0);
        assert_eq!(surface.lock().events.len(), 2);
    }
}
