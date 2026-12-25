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
    /// What the program hears of it, if it does.
    pub fn told(&mut self, touch: Touch, pointer: i32, x: f32, y: f32) -> Option<Event> {
        let Some(at) = self.0.iter().position(|finger| finger.0 == pointer) else {
            return (touch == Touch::Down).then(|| Event::Down(self.take(pointer), x, y));
        };
        match touch {
            Touch::Down => None,
            Touch::Move => Some(Event::Move(self.0[at].1, x, y)),
            Touch::Up => Some(Event::Up(self.0.remove(at).1, x, y)),
            Touch::Taken => Some(Event::Up(self.0.remove(at).1, TAKEN, TAKEN)),
        }
    }

    fn take(&mut self, pointer: i32) -> i32 {
        let taken = |id: &i32| self.0.iter().any(|finger| finger.1 == *id);
        let id = (0..).find(|id| !taken(id)).unwrap_or_default();
        self.0.push((pointer, id));
        id
    }

    /// The system took all of them.
    pub fn taken(&mut self) -> impl Iterator<Item = Event> {
        let fingers = std::mem::take(&mut self.0).into_iter();
        fingers.map(|(_, id)| Event::Up(id, TAKEN, TAKEN))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finger_has_the_smallest_free_number_until_it_is_up() {
        let mut fingers = Fingers::default();
        let rows = [
            (Touch::Move, 70, None),
            (Touch::Down, 70, Some(Event::Down(0, 1.0, 2.0))),
            (Touch::Down, 70, None),
            (Touch::Down, 71, Some(Event::Down(1, 1.0, 2.0))),
            (Touch::Up, 70, Some(Event::Up(0, 1.0, 2.0))),
            (Touch::Move, 70, None),
            (Touch::Move, 71, Some(Event::Move(1, 1.0, 2.0))),
            (Touch::Down, 72, Some(Event::Down(0, 1.0, 2.0))),
            (Touch::Taken, 71, Some(Event::Up(1, -1.0, -1.0))),
            (Touch::Up, 72, Some(Event::Up(0, 1.0, 2.0))),
            (Touch::Down, 73, Some(Event::Down(0, 1.0, 2.0))),
            (Touch::Down, 74, Some(Event::Down(1, 1.0, 2.0))),
            (Touch::Up, 73, Some(Event::Up(0, 1.0, 2.0))),
            (Touch::Down, 75, Some(Event::Down(0, 1.0, 2.0))),
        ];
        for (touch, pointer, told) in rows {
            assert_eq!(fingers.told(touch, pointer, 1.0, 2.0), told, "{pointer}");
        }
        let all: Vec<_> = fingers.taken().collect();
        assert_eq!(all, [1, 0].map(|id| Event::Up(id, -1.0, -1.0)));
        assert_eq!(fingers.told(Touch::Up, 75, 1.0, 2.0), None);
    }
}
