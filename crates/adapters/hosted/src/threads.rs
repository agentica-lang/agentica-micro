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
};

use micro_link::{End, Line, Links, Machine, Pipe, Side};

use crate::{cli::Options, heap};

const MAX_VMS: usize = 256;

pub enum News {
    Stdin,
    Socket(u64),
    Link,
}

pub struct Wake {
    sender: Sender<News>,
    pending: AtomicBool,
    stopped: AtomicBool,
}

impl Wake {
    pub fn channel() -> (Arc<Self>, Receiver<News>) {
        let (sender, receiver) = mpsc::channel();
        (
            Arc::new(Self {
                sender,
                pending: AtomicBool::new(false),
                stopped: AtomicBool::new(false),
            }),
            receiver,
        )
    }

    pub fn sender(&self) -> Sender<News> {
        self.sender.clone()
    }

    pub fn received(&self) {
        self.pending.swap(false, AcqRel);
    }

    fn ring(&self) {
        if !self.pending.swap(true, Release) {
            let _ = self.sender.send(News::Link);
        }
    }
}

struct Slot(Arc<Program>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.slots.fetch_sub(1, Relaxed);
    }
}

struct SharedPipe {
    pipe: Mutex<Pipe>,
    _slot: Slot,
}

pub struct ThreadLine {
    shared: Arc<SharedPipe>,
    other: Arc<Wake>,
    side: Side,
}

impl Line for ThreadLine {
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

type Run = fn(&Links<Threads>, Options, &[u8], Receiver<News>, bool) -> Result<i32, String>;

struct Program {
    options: Options,
    bytes: Vec<u8>,
    run: Run,
    slots: AtomicUsize,
}

struct Child {
    wake: Arc<Wake>,
    thread: JoinHandle<()>,
}

pub struct Threads {
    program: Arc<Program>,
    wake: Arc<Wake>,
    children: RefCell<Vec<Child>>,
}

impl Threads {
    fn new(program: Arc<Program>, wake: Arc<Wake>) -> Self {
        Self {
            program,
            wake,
            children: RefCell::default(),
        }
    }

    pub fn run(mut options: Options, bytes: Vec<u8>, run: Run) -> Result<i32, String> {
        let args = std::mem::take(&mut options.args);
        let program = Arc::new(Program {
            options,
            bytes,
            run,
            slots: AtomicUsize::new(1),
        });
        let (wake, news) = Wake::channel();
        let links = Links::new(Self::new(program.clone(), wake), None);
        (program.run)(&links, program.options(args), &program.bytes, news, true)
    }

    pub fn wake(&self) -> &Arc<Wake> {
        &self.wake
    }

    pub(crate) fn stopped(&self) -> bool {
        self.wake.stopped.load(Acquire)
    }

    pub(crate) fn join_children(&self) {
        let children = self.children.take();
        for child in &children {
            child.wake.stopped.store(true, Release);
            child.wake.ring();
        }
        for child in children {
            let _ = child.thread.join();
        }
    }
}

impl Program {
    fn options(&self, args: Vec<String>) -> Options {
        Options {
            args,
            ..self.options.clone()
        }
    }
}

impl Machine for Threads {
    type Line = ThreadLine;

    fn cores(&self) -> usize {
        heap::host_io(|| thread::available_parallelism().map_or(1, usize::from))
    }

    fn start(&self, args: Vec<String>, room: usize) -> Result<ThreadLine, &'static str> {
        heap::host_io(|| {
            let mut children = self.children.borrow_mut();
            let mut i = 0;
            while i < children.len() {
                if children[i].thread.is_finished() {
                    let _ = children.swap_remove(i).thread.join();
                } else {
                    i += 1;
                }
            }
            self.program
                .slots
                .fetch_update(Relaxed, Relaxed, |n| (n < MAX_VMS).then_some(n + 1))
                .map_err(
                    |_| "Link: the limit is 256 VMs including the first VM and retained peers",
                )?;
            let slot = Slot(self.program.clone());
            let pipe = Pipe::new(room).map_err(|_| "Link: no memory for the pipe")?;
            let shared = Arc::new(SharedPipe {
                pipe: Mutex::new(pipe),
                _slot: slot,
            });
            let (wake, news) = Wake::channel();
            let parent = ThreadLine {
                shared: shared.clone(),
                other: self.wake.clone(),
                side: Side::Child,
            };
            let live = shared.clone();
            let program = self.program.clone();
            let options = program.options(args.clone());
            let child = Self::new(program.clone(), wake.clone());
            let thread = thread::Builder::new()
                .name("agentica-vm".into())
                .spawn(move || {
                    let _live = live;
                    let links = Links::new(child, Some(parent));
                    if let Err(message) =
                        (program.run)(&links, options, &program.bytes, news, false)
                    {
                        eprintln!("agentica: {message}");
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

impl Drop for Threads {
    fn drop(&mut self) {
        self.join_children();
    }
}
