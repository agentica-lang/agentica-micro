use std::cell::{Cell, RefCell};
use std::rc::Rc;

use micro_link::{Line, Pipe, Side};
use micro_testkit::Counting;

#[global_allocator]
static COUNTING: Counting = Counting;

/// The news of each side, by `Side`.
pub type News = Rc<[Cell<bool>; 2]>;

/// An end of a pipe on one thread. It holds its user to the contract of
/// `Line`: no `change` inside another, and no memory asked for or freed there.
pub struct FakeLine {
    pipe: Rc<RefCell<Pipe>>,
    news: News,
    side: Side,
}

impl FakeLine {
    pub fn pair(room: usize) -> ([Self; 2], News) {
        let pipe = Rc::new(RefCell::new(Pipe::new(room).unwrap()));
        let news = News::default();
        let ends = [Side::Parent, Side::Child].map(|side| Self {
            pipe: pipe.clone(),
            news: news.clone(),
            side,
        });
        (ends, news)
    }
}

impl Line for FakeLine {
    fn change<R>(&self, change: impl FnOnce(&mut Pipe, Side) -> (R, bool)) -> R {
        let mut pipe = self.pipe.try_borrow_mut().expect("a change in a change");
        let memory = || (Counting::attempts(), Counting::live());
        let before = memory();
        let (result, news) = change(&mut pipe, self.side);
        assert_eq!(memory(), before, "memory moved with the lock held");
        drop(pipe);
        if news {
            self.news[self.side.other() as usize].set(true);
        }
        result
    }
}
