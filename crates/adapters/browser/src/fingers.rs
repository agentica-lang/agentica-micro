//! The fingers on the canvas, as `Touch.java` has them on Android: a program
//! hears of one from its `Down` to its `Up`, with the smallest number that is
//! free. The mouse is one too, while its button is down.

use micro_canvas::event::Event;

/// Where a finger is that the system took away.
const TAKEN: f32 = -1.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Touch {
    Down,
    Move,
    Up,
    Taken,
}

/// The pointers of the browser that are down, each with its number, in the
/// order they came down.
#[derive(Default)]
pub struct Fingers(Vec<(i32, i32)>);

impl Fingers {
    /// What the program hears of it: nothing of a pointer that is not down. The
    /// system that takes one finger ends all of them, as `Canvas` says.
    pub fn told(&mut self, touch: Touch, pointer: i32, x: f32, y: f32) -> Vec<Event> {
        let at = self.0.iter().position(|finger| finger.0 == pointer);
        match (touch, at) {
            (Touch::Down, None) => vec![Event::Down(self.take(pointer), x, y)],
            (Touch::Move, Some(at)) => vec![Event::Move(self.0[at].1, x, y)],
            (Touch::Up, Some(at)) => vec![Event::Up(self.0.remove(at).1, x, y)],
            (Touch::Taken, Some(_)) => self.taken(),
            _ => Vec::new(),
        }
    }

    fn take(&mut self, pointer: i32) -> i32 {
        let taken = |id: &i32| self.0.iter().any(|finger| finger.1 == *id);
        let id = (0..).find(|id| !taken(id)).unwrap_or_default();
        self.0.push((pointer, id));
        id
    }

    /// The system took all of them.
    pub fn taken(&mut self) -> Vec<Event> {
        let fingers = self.0.drain(..);
        fingers.map(|(_, id)| Event::Up(id, TAKEN, TAKEN)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finger_has_the_smallest_free_number_until_it_is_up() {
        use Event::{Down, Move, Up};
        let mut fingers = Fingers::default();
        let rows: [(Touch, i32, &[Event]); 14] = [
            (Touch::Move, 70, &[]),
            (Touch::Down, 70, &[Down(0, 1.0, 2.0)]),
            (Touch::Down, 70, &[]),
            (Touch::Down, 71, &[Down(1, 1.0, 2.0)]),
            (Touch::Up, 70, &[Up(0, 1.0, 2.0)]),
            (Touch::Move, 70, &[]),
            (Touch::Move, 71, &[Move(1, 1.0, 2.0)]),
            (Touch::Down, 72, &[Down(0, 1.0, 2.0)]),
            (Touch::Taken, 70, &[]),
            // One is taken, and all of them end, in the order they came down.
            (Touch::Taken, 72, &[Up(1, -1.0, -1.0), Up(0, -1.0, -1.0)]),
            (Touch::Taken, 71, &[]),
            (Touch::Up, 71, &[]),
            (Touch::Down, 73, &[Down(0, 1.0, 2.0)]),
            (Touch::Up, 73, &[Up(0, 1.0, 2.0)]),
        ];
        for (touch, pointer, told) in rows {
            assert_eq!(fingers.told(touch, pointer, 1.0, 2.0), told, "{pointer}");
        }
    }
}
