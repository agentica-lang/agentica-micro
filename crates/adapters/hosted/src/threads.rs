//! Native VM threads and their shared pipes.

use std::{
    cell::RefCell,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{
            AtomicBool, AtomicUsize,
            Ordering::{AcqRel, Acquire, Relaxed, Release},
        },
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

pub use micro_link::Links;
use micro_link::{End, Line, Machine, Pipe, Side};

use crate::heap;

pub const NATIVE_LIMIT: (usize, &str) = (
    256,
    "Link: the limit is 256 VMs including the first VM and retained peers",
);

pub enum News {
    Stdin,
    Socket(u64),
    Link,
}

pub type Notify = Arc<dyn Fn() + Send + Sync>;

pub struct Wake {
    sender: Option<Sender<News>>,
    on_ring: Option<Notify>,
    on_stop: Option<Notify>,
    pending: AtomicBool,
    stopped: AtomicBool,
}

impl Wake {
    pub fn channel() -> (Arc<Self>, Receiver<News>) {
        Self::channel_with_notify(None, None)
    }

    pub fn channel_with_notify(
        on_ring: Option<Notify>,
        on_stop: Option<Notify>,
    ) -> (Arc<Self>, Receiver<News>) {
        let (sender, receiver) = mpsc::channel();
        (
            Arc::new(Self {
                sender: Some(sender),
                on_ring,
                on_stop,
                pending: AtomicBool::new(false),
                stopped: AtomicBool::new(false),
            }),
            receiver,
        )
    }

    pub fn sender(&self) -> Sender<News> {
        self.sender.as_ref().expect("channel wake").clone()
    }

    pub fn has_news(&self) -> bool {
        self.pending.load(Acquire)
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Acquire)
    }

    pub fn received(&self) {
        self.pending.swap(false, AcqRel);
    }

    pub fn stop(&self) {
        self.stopped.store(true, Release);
        if let Some(sender) = &self.sender {
            let _ = sender.send(News::Link);
        }
        if let Some(notify) = &self.on_stop {
            notify();
        }
    }

    fn ring(&self) {
        if !self.pending.swap(true, Release) {
            if let Some(sender) = &self.sender {
                let _ = sender.send(News::Link);
            }
            if let Some(notify) = &self.on_ring {
                notify();
            }
        }
    }
}

struct Slot<P: Send + Sync + 'static>(Arc<Program<P>>);

impl<P: Send + Sync + 'static> Drop for Slot<P> {
    fn drop(&mut self) {
        self.0.slots.fetch_sub(1, Relaxed);
    }
}

struct SharedPipe<P: Send + Sync + 'static> {
    pipe: Mutex<Pipe>,
    _slot: Slot<P>,
}

pub struct ThreadLine<P: Send + Sync + 'static> {
    shared: Arc<SharedPipe<P>>,
    other: Arc<Wake>,
    side: Side,
}

impl<P: Send + Sync + 'static> Line for ThreadLine<P> {
    fn change<R>(&self, change: impl FnOnce(&mut Pipe, Side) -> (R, bool)) -> R {
        let (result, news) = {
            let mut pipe = self
                .shared
                .pipe
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            change(&mut pipe, self.side)
        };
        if news {
            heap::host_io(|| self.other.ring());
        }
        result
    }
}

pub type ChildRun<P> =
    fn(&Links<Threads<P>>, &P, Vec<String>, Receiver<News>) -> Result<(), String>;

struct Program<P: Send + Sync + 'static> {
    shared: P,
    limit: (usize, &'static str),
    notify: Option<Notify>,
    child: ChildRun<P>,
    on_error: fn(&P, &str),
    slots: AtomicUsize,
}

struct Child {
    wake: Arc<Wake>,
    thread: JoinHandle<()>,
}

pub struct Threads<P: Send + Sync + 'static> {
    program: Arc<Program<P>>,
    wake: Arc<Wake>,
    children: RefCell<Vec<Child>>,
}

impl<P: Send + Sync + 'static> Threads<P> {
    fn new(program: Arc<Program<P>>, wake: Arc<Wake>) -> Self {
        Self {
            program,
            wake,
            children: RefCell::default(),
        }
    }

    pub fn run<R>(
        shared: P,
        limit: (usize, &'static str),
        notify: Option<Notify>,
        child: ChildRun<P>,
        on_error: fn(&P, &str),
        first: impl FnOnce(&Links<Self>, &P, Receiver<News>) -> R,
    ) -> R {
        let program = Arc::new(Program {
            shared,
            limit,
            notify: notify.clone(),
            child,
            on_error,
            slots: AtomicUsize::new(1),
        });
        let (wake, news) = Wake::channel_with_notify(notify, None);
        let links = Links::new(Self::new(program.clone(), wake), None);
        first(&links, &program.shared, news)
    }

    pub fn wake(&self) -> &Arc<Wake> {
        &self.wake
    }

    pub fn stopped(&self) -> bool {
        self.wake.is_stopped()
    }

    /// The wait of a VM that hears of nothing but its pipes: until there is news,
    /// it has to stop, or `limit` is up.
    pub fn wait(&self, news: &Receiver<News>, limit: Option<Duration>) {
        match limit {
            Some(Duration::ZERO) => return,
            // The first one of a thread takes memory, which is not the program's.
            Some(limit) => drop(heap::host_io(|| news.recv_timeout(limit))),
            None => drop(heap::host_io(|| news.recv())),
        }
        self.wake.received();
    }

    pub fn join_children(&self) {
        let children = self.children.take();
        for child in &children {
            child.wake.stop();
        }
        for child in children {
            let _ = child.thread.join();
        }
    }
}

impl<P: Send + Sync + 'static> Machine for Threads<P> {
    type Line = ThreadLine<P>;

    fn cores(&self) -> usize {
        heap::host_io(|| thread::available_parallelism().map_or(1, usize::from))
    }

    fn start(&self, args: Vec<String>, room: usize) -> Result<ThreadLine<P>, &'static str> {
        heap::host_io(|| {
            // A copy outside the parent's budget; `start` drops the original
            // after `host_io`, which gives its bytes back.
            let args: Vec<String> = args.to_vec();
            let mut children = self.children.borrow_mut();
            let mut i = 0;
            while i < children.len() {
                if children[i].thread.is_finished() {
                    let _ = children.swap_remove(i).thread.join();
                } else {
                    i += 1;
                }
            }
            let (max_vms, limit_error) = self.program.limit;
            self.program
                .slots
                .fetch_update(Relaxed, Relaxed, |n| (n < max_vms).then_some(n + 1))
                .map_err(|_| limit_error)?;
            let slot = Slot(self.program.clone());
            let pipe = Pipe::new(room).map_err(|_| "Link: no memory for the pipe")?;
            let shared = Arc::new(SharedPipe {
                pipe: Mutex::new(pipe),
                _slot: slot,
            });
            // On Apple the first lock of a mutex takes memory: here no VM pays it.
            drop(shared.pipe.lock());
            let (wake, news) = Wake::channel_with_notify(None, self.program.notify.clone());
            let parent = ThreadLine {
                shared: shared.clone(),
                other: self.wake.clone(),
                side: Side::Child,
            };
            let live = shared.clone();
            let program = self.program.clone();
            let child = Self::new(program.clone(), wake.clone());
            let thread = thread::Builder::new()
                .name("agentica-vm".into())
                .spawn(move || {
                    let _live = live;
                    let links = Links::new(child, Some(parent));
                    if let Err(message) = (program.child)(&links, &program.shared, args, news) {
                        (program.on_error)(&program.shared, &message);
                        links.leave(End::Crashed, &message);
                    }
                })
                .map_err(|_| "Link: the system gave no thread")?;
            children.push(Child {
                wake: wake.clone(),
                thread,
            });
            Ok(ThreadLine {
                shared,
                other: wake,
                side: Side::Parent,
            })
        })
    }
}

impl<P: Send + Sync + 'static> Drop for Threads<P> {
    fn drop(&mut self) {
        self.join_children();
    }
}
