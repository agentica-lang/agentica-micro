//! `Link` in a page: the first VM starts the others, each in a Web Worker.
//! `page/workers.js` and `page/child.js` carry what they tell each other.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use micro_hosted::heap;
use micro_link::{Machine, Post, Side, Told, Twin};

const MAX_CHILDREN: usize = 15;
/// The number of the first VM in a child. Its own children count from 1.
const PARENT: usize = 0;

const NO_MEMORY: &str = "Link: no memory for the pipe";

#[link(wasm_import_module = "page")]
unsafe extern "C" {
    safe fn cores() -> usize;
    /// The next argument of the VM that `spawn` starts.
    fn argument(text: *const u8, length: usize);
    /// Whether the browser gave a Worker.
    safe fn spawn(peer: usize, room: usize) -> bool;
    fn tell(
        peer: usize,
        told: usize,
        first: *const u8,
        first_length: usize,
        rest: *const u8,
        rest_length: usize,
    );
}

/// The way to a Worker, or to the page.
pub struct Way(usize);

impl Post for Way {
    fn tell(&self, told: Told, [first, rest]: [&[u8]; 2]) {
        let told = Told::ALL.iter().position(|other| *other == told);
        let told = told.expect("each one is there");
        let (at, length) = (first.as_ptr(), first.len());
        // SAFETY: the page only reads the two parts, before it returns.
        unsafe { tell(self.0, told, at, length, rest.as_ptr(), rest.len()) }
    }
}

struct Peer {
    number: usize,
    twin: Weak<Twin<Way>>,
    /// Its Worker ended.
    gone: bool,
}

thread_local! {
    static PEERS: RefCell<Vec<Peer>> = const { RefCell::new(Vec::new()) };
}

fn open(number: usize, room: usize, side: Side) -> Result<Rc<Twin<Way>>, &'static str> {
    let twin = Rc::new(Twin::new(room, side, Way(number)).map_err(|_| NO_MEMORY)?);
    PEERS.with_borrow_mut(|peers| {
        peers.push(Peer {
            number,
            twin: Rc::downgrade(&twin),
            gone: false,
        });
    });
    Ok(twin)
}

/// The end of a child.
pub fn parent(room: usize) -> Result<Rc<Twin<Way>>, &'static str> {
    open(PARENT, room, Side::Child)
}

pub enum Workers {
    First,
    Child,
}

impl Machine for Workers {
    type Line = Rc<Twin<Way>>;

    fn cores(&self) -> usize {
        cores()
    }

    fn start(&self, args: Vec<String>, room: usize) -> Result<Self::Line, &'static str> {
        if matches!(self, Self::Child) {
            return Err("Link: in a page only the first VM starts others");
        }
        let number = PEERS.with_borrow_mut(|peers| {
            peers.retain(|peer| !peer.gone || peer.twin.strong_count() > 0);
            let free = (1..).find(|number| peers.iter().all(|peer| peer.number != *number));
            free.filter(|number| *number <= MAX_CHILDREN)
        });
        let number =
            number.ok_or("Link: the limit is 16 VMs including the first VM and retained peers")?;
        let twin = heap::host_io(|| open(number, room, Side::Parent))?;
        for arg in &args {
            // SAFETY: the page only reads the text, before it returns.
            unsafe { argument(arg.as_ptr(), arg.len()) }
        }
        if !spawn(number, room) {
            gone(number);
            return Err("Link: the browser gave no Worker");
        }
        Ok(twin)
    }
}

/// What the other VM told. `true` is news for the program.
pub fn hear(number: usize, told: usize, bytes: &[u8]) -> bool {
    let twin = PEERS.with_borrow(|peers| {
        let peer = peers.iter().find(|peer| peer.number == number);
        peer.and_then(|peer| peer.twin.upgrade())
    });
    twin.is_some_and(|twin| twin.hear(Told::ALL[told], bytes))
}

/// The Worker is over, and tells nothing more.
#[unsafe(no_mangle)]
extern "C" fn gone(number: usize) {
    PEERS.with_borrow_mut(|peers| {
        for peer in peers.iter_mut().filter(|peer| peer.number == number) {
            peer.gone = true;
        }
    });
}
