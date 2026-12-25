//! The input that a program reads with `Canvas.event`.

use std::collections::VecDeque;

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
    /// the newest reading of each kind is kept (see `Events::push`).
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

/// The input that the program has not read.
#[derive(Default)]
pub struct Events {
    queue: VecDeque<Event>,
    /// The program has not heard of the size.
    resized: bool,
}

impl Events {
    pub const fn new() -> Self {
        Self {
            queue: VecDeque::new(),
            resized: false,
        }
    }

    pub fn is_empty(&self) -> bool {
        !self.resized && self.queue.is_empty()
    }

    pub fn clear(&mut self) {
        self.resized = false;
        self.queue.clear();
    }

    pub fn resize(&mut self) {
        self.resized = true;
    }

    pub fn drop_sensors(&mut self) {
        self.queue
            .retain(|event| !matches!(event, Event::Sensor(..)));
    }

    /// `false` when it was the typed input that did not fit.
    pub fn push(&mut self, event: Event) -> bool {
        // A sensor reading replaces the last unread one of its kind: at
        // the rate they come, only the newest one is worth reading, and
        // the queue stays short however long the program does not read.
        if let Event::Sensor(kind, ..) = &event {
            let kind = *kind;
            self.queue.retain(|queued| match queued {
                Event::Sensor(other, ..) => *other != kind,
                _ => true,
            });
        }
        match (self.queue.back_mut(), &event) {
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
            _ => self.queue.push_back(event),
        }
        if self.queue.len() <= MAX_EVENTS {
            return true;
        }
        let find = |drops: fn(&Event) -> bool| self.queue.iter().position(drops);
        let oldest = find(|event| matches!(event, Event::Move(..)))
            .or(find(|event| matches!(event, Event::Sensor(..))))
            .or(find(|event| !event.is_typed()));
        self.queue.remove(oldest.unwrap_or(MAX_EVENTS));
        oldest.is_some()
    }

    /// Queues what was typed or pasted; a line break and any other control
    /// character is a space. `false` when its end did not fit.
    pub fn push_text(&mut self, text: &str) -> bool {
        let clean = |c: char| if c.is_control() { ' ' } else { c };
        let taken = text.floor_char_boundary(MAX_PASTE);
        let mut rest = &text[..taken];
        while !rest.is_empty() {
            let (part, after) = rest.split_at(rest.floor_char_boundary(MAX_TEXT));
            if !self.push(Event::Text(part.chars().map(clean).collect())) {
                return false;
            }
            rest = after;
        }
        taken == text.len()
    }

    pub fn pop(&mut self) -> Option<Event> {
        if std::mem::take(&mut self.resized) {
            return Some(Event::Resize);
        }
        if let Some(Event::Backspace(count @ 2..)) = self.queue.front_mut() {
            *count -= 1;
            return Some(Event::Backspace(1));
        }
        self.queue.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sensor reading replaces the last unread one of its kind, and
    /// leaves the other kind and everything else where it was.
    #[test]
    fn a_sensor_reading_replaces_the_last_unread_one_of_its_kind() {
        let mut events = Events::new();
        for event in [
            Event::Sensor(0, 1.0, 0.0, 0.0),
            Event::Text("x".into()),
            Event::Sensor(1, 2.0, 0.0, 0.0),
            Event::Sensor(0, 3.0, 0.0, 0.0),
        ] {
            assert!(events.push(event));
        }
        assert_eq!(
            events.queue,
            [
                Event::Text("x".into()),
                Event::Sensor(1, 2.0, 0.0, 0.0),
                Event::Sensor(0, 3.0, 0.0, 0.0),
            ]
        );
    }
}
