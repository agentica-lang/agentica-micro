use std::num::NonZeroUsize;

use micro_ports::{Host, StdinRead};
use micro_vm::Wait;

#[cfg(any(target_os = "wasi", test))]
const EVENTTYPE_FD_READ: u8 = 1;
#[cfg(any(target_os = "wasi", test))]
const USERDATA_STDIN: u64 = 1;
#[cfg(any(target_os = "wasi", test))]
const USERDATA_TIMER: u64 = 2;
#[cfg(target_os = "wasi")]
const STDIN_FD: u32 = 0;
#[cfg(target_os = "wasi")]
const CLOCKID_MONOTONIC: u32 = 1;
#[cfg(target_os = "wasi")]
const EVENTTYPE_CLOCK: u8 = 0;
#[cfg(target_os = "wasi")]
const ERRNO_AGAIN: u16 = 6;
#[cfg(target_os = "wasi")]
const ERRNO_INTR: u16 = 27;

#[cfg(any(target_os = "wasi", test))]
#[repr(C)]
struct IoVecMut {
    buf: *mut u8,
    buf_len: usize,
}

#[cfg(any(target_os = "wasi", test))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Subscription {
    userdata: u64,
    u: SubscriptionU,
}

#[cfg(any(target_os = "wasi", test))]
#[repr(C)]
#[derive(Clone, Copy)]
struct SubscriptionU {
    tag: u8,
    u: SubscriptionUU,
}

#[cfg(any(target_os = "wasi", test))]
#[repr(C)]
#[derive(Clone, Copy)]
union SubscriptionUU {
    clock: SubscriptionClock,
    fd_read: SubscriptionFdReadwrite,
}

#[cfg(any(target_os = "wasi", test))]
#[repr(C)]
#[derive(Clone, Copy)]
struct SubscriptionClock {
    id: u32,
    timeout: u64,
    precision: u64,
    flags: u16,
}

#[cfg(any(target_os = "wasi", test))]
#[repr(C)]
#[derive(Clone, Copy)]
struct SubscriptionFdReadwrite {
    file_descriptor: u32,
}

#[cfg(any(target_os = "wasi", test))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Event {
    pub(super) userdata: u64,
    pub(super) error: u16,
    pub(super) kind: u8,
    pub(super) fd_readwrite: EventFdReadwrite,
}

#[cfg(any(target_os = "wasi", test))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct EventFdReadwrite {
    pub(super) nbytes: u64,
    pub(super) flags: u16,
}

#[cfg(target_os = "wasi")]
impl Subscription {
    fn fd_read(userdata: u64, file_descriptor: u32) -> Self {
        Self {
            userdata,
            u: SubscriptionU {
                tag: EVENTTYPE_FD_READ,
                u: SubscriptionUU {
                    fd_read: SubscriptionFdReadwrite { file_descriptor },
                },
            },
        }
    }

    fn clock_rel(userdata: u64, timeout_ns: u64) -> Self {
        Self {
            userdata,
            u: SubscriptionU {
                tag: EVENTTYPE_CLOCK,
                u: SubscriptionUU {
                    clock: SubscriptionClock {
                        id: CLOCKID_MONOTONIC,
                        timeout: timeout_ns,
                        precision: 0,
                        flags: 0,
                    },
                },
            },
        }
    }
}

#[cfg(any(target_os = "wasi", test))]
impl Event {
    const fn zeroed() -> Self {
        Self {
            userdata: 0,
            error: 0,
            kind: 0,
            fd_readwrite: EventFdReadwrite {
                nbytes: 0,
                flags: 0,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WaitPlan {
    Ready,
    Poll {
        timeout_ns: Option<u64>,
        stdin: bool,
    },
}

pub(super) fn plan_wait(now_ns: u64, wait: Wait) -> WaitPlan {
    let timeout_ns = wait.until_ns.map(|until| until.saturating_sub(now_ns));
    match (timeout_ns, wait.stdin) {
        (Some(0), _) => WaitPlan::Ready,
        (timeout_ns, stdin) => WaitPlan::Poll { timeout_ns, stdin },
    }
}

pub(super) fn wait_step<H: Host>(host: &mut H, wait: Wait, mut poll: impl FnMut(&mut H, WaitPlan)) {
    let plan = plan_wait(host.now_ns(), wait);
    poll(host, plan);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(any(target_os = "wasi", test)), allow(dead_code))]
pub(super) enum PollStdin {
    Ready,
    Pending,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(any(target_os = "wasi", test)), allow(dead_code))]
pub(super) enum FdRead {
    Bytes(usize),
    Pending,
    Failed,
}

#[cfg(any(target_os = "wasi", test))]
pub(super) fn interpret_stdin_poll(events: &[Event]) -> PollStdin {
    for event in events {
        if event.userdata != USERDATA_STDIN {
            continue;
        }
        return if event.error != 0 {
            PollStdin::Failed
        } else {
            PollStdin::Ready
        };
    }
    PollStdin::Pending
}

pub(super) fn read_stdin_with(
    poll: impl FnOnce() -> PollStdin,
    read: impl FnOnce(&mut [u8]) -> FdRead,
    buf: &mut [u8],
) -> StdinRead {
    match poll() {
        PollStdin::Pending => StdinRead::Pending,
        PollStdin::Failed => StdinRead::Failed,
        PollStdin::Ready => match read(buf) {
            FdRead::Bytes(0) => StdinRead::Eof,
            FdRead::Bytes(n) => NonZeroUsize::new(n).map_or(StdinRead::Pending, StdinRead::Bytes),
            FdRead::Pending => StdinRead::Pending,
            FdRead::Failed => StdinRead::Failed,
        },
    }
}

#[cfg(target_os = "wasi")]
#[link(wasm_import_module = "wasi_snapshot_preview1")]
unsafe extern "C" {
    fn poll_oneoff(
        in_: *const Subscription,
        out: *mut Event,
        nsubscriptions: usize,
        nevents: *mut usize,
    ) -> u16;

    fn fd_read(fd: u32, iovs: *const IoVecMut, iovs_len: usize, nread: *mut usize) -> u16;
}

#[cfg(target_os = "wasi")]
fn call_poll_oneoff(subs: &[Subscription], events: &mut [Event]) -> Result<usize, u16> {
    assert!(events.len() >= subs.len());
    let mut nevents = 0usize;
    // SAFETY: `subs` and `events` are valid slices of `Subscription` and `Event`
    // matching the `wasi_snapshot_preview1` ABI, `events.len() >= subs.len()`,
    // and `nevents` is a valid out-pointer.
    let errno =
        unsafe { poll_oneoff(subs.as_ptr(), events.as_mut_ptr(), subs.len(), &mut nevents) };
    if errno == 0 {
        Ok(nevents.min(events.len()))
    } else {
        Err(errno)
    }
}

#[cfg(target_os = "wasi")]
fn poll_stdin_now() -> PollStdin {
    let subs = [
        Subscription::fd_read(USERDATA_STDIN, STDIN_FD),
        Subscription::clock_rel(USERDATA_TIMER, 0),
    ];
    let mut events = [Event::zeroed(); 2];
    loop {
        match call_poll_oneoff(&subs, &mut events) {
            Ok(n) => return interpret_stdin_poll(&events[..n]),
            Err(ERRNO_INTR) => continue,
            Err(_) => return PollStdin::Failed,
        }
    }
}

#[cfg(target_os = "wasi")]
fn fd_read_stdin(buf: &mut [u8]) -> FdRead {
    let iov = IoVecMut {
        buf: buf.as_mut_ptr(),
        buf_len: buf.len(),
    };
    let mut nread = 0usize;
    // SAFETY: `iov` points to a valid `IoVecMut` whose `buf` and `buf_len`
    // describe the writable slice `buf`, and `nread` is a valid out-pointer.
    let errno = unsafe { fd_read(STDIN_FD, &iov, 1, &mut nread) };
    match errno {
        0 => FdRead::Bytes(nread.min(buf.len())),
        ERRNO_INTR | ERRNO_AGAIN => FdRead::Pending,
        _ => FdRead::Failed,
    }
}

#[cfg(target_os = "wasi")]
pub(super) fn read_stdin_now(buf: &mut [u8]) -> StdinRead {
    read_stdin_with(poll_stdin_now, fd_read_stdin, buf)
}

#[cfg(target_os = "wasi")]
pub(super) fn wait_until(plan: WaitPlan) {
    let WaitPlan::Poll { timeout_ns, stdin } = plan else {
        return;
    };
    let mut subs = [Subscription::clock_rel(0, 0); 2];
    let mut count = 0;
    if stdin {
        subs[count] = Subscription::fd_read(USERDATA_STDIN, STDIN_FD);
        count += 1;
    }
    if let Some(ns) = timeout_ns {
        subs[count] = Subscription::clock_rel(USERDATA_TIMER, ns);
        count += 1;
    }
    if count == 0 {
        return;
    }
    let mut events = [Event::zeroed(); 2];
    let _ = call_poll_oneoff(&subs[..count], &mut events[..count]);
}

#[cfg(not(target_os = "wasi"))]
pub(super) fn read_stdin_now(buf: &mut [u8]) -> StdinRead {
    read_stdin_with(|| PollStdin::Failed, |_| FdRead::Failed, buf)
}

#[cfg(not(target_os = "wasi"))]
pub(super) fn wait_until(_plan: WaitPlan) {}

#[cfg(test)]
mod tests {
    use super::*;
    use micro_ports::Clock;
    use micro_testkit::{FakeHost, StdinEvent};
    use micro_vm::{Exit, TURN_STEPS, Vm, run_to_end};
    use std::mem::{align_of, offset_of, size_of};

    const FD_READWRITE_HANGUP: u16 = 1;

    #[test]
    fn wasi_abi_layout_matches_preview1() {
        assert_eq!(size_of::<IoVecMut>(), 2 * size_of::<usize>());
        assert_eq!(align_of::<IoVecMut>(), align_of::<usize>());
        assert_eq!(offset_of!(IoVecMut, buf), 0);
        assert_eq!(offset_of!(IoVecMut, buf_len), size_of::<usize>());

        assert_eq!(size_of::<Subscription>(), 48);
        assert_eq!(align_of::<Subscription>(), 8);
        assert_eq!(offset_of!(Subscription, userdata), 0);
        assert_eq!(offset_of!(Subscription, u), 8);
        assert_eq!(offset_of!(SubscriptionU, tag), 0);
        assert_eq!(offset_of!(SubscriptionU, u), 8);
        assert_eq!(size_of::<SubscriptionClock>(), 32);
        assert_eq!(offset_of!(SubscriptionClock, id), 0);
        assert_eq!(offset_of!(SubscriptionClock, timeout), 8);
        assert_eq!(offset_of!(SubscriptionClock, precision), 16);
        assert_eq!(offset_of!(SubscriptionClock, flags), 24);

        assert_eq!(size_of::<Event>(), 32);
        assert_eq!(align_of::<Event>(), 8);
        assert_eq!(offset_of!(Event, userdata), 0);
        assert_eq!(offset_of!(Event, error), 8);
        assert_eq!(offset_of!(Event, kind), 10);
        assert_eq!(offset_of!(Event, fd_readwrite), 16);
        assert_eq!(offset_of!(EventFdReadwrite, nbytes), 0);
        assert_eq!(offset_of!(EventFdReadwrite, flags), 8);
    }

    #[test]
    fn plan_wait_chooses_earliest_deadline_or_stdin() {
        assert_eq!(
            plan_wait(
                100,
                Wait {
                    until_ns: Some(250),
                    stdin: true,
                    host: false,
                    net: false,
                }
            ),
            WaitPlan::Poll {
                timeout_ns: Some(150),
                stdin: true,
            }
        );
        assert_eq!(
            plan_wait(
                100,
                Wait {
                    until_ns: Some(250),
                    stdin: false,
                    host: false,
                    net: false,
                }
            ),
            WaitPlan::Poll {
                timeout_ns: Some(150),
                stdin: false,
            }
        );
        assert_eq!(
            plan_wait(
                100,
                Wait {
                    until_ns: None,
                    stdin: true,
                    host: false,
                    net: false,
                }
            ),
            WaitPlan::Poll {
                timeout_ns: None,
                stdin: true,
            }
        );
        assert_eq!(
            plan_wait(
                250,
                Wait {
                    until_ns: Some(250),
                    stdin: true,
                    host: false,
                    net: false,
                }
            ),
            WaitPlan::Ready
        );
        assert_eq!(
            plan_wait(
                300,
                Wait {
                    until_ns: Some(250),
                    stdin: false,
                    host: false,
                    net: false,
                }
            ),
            WaitPlan::Ready
        );
    }

    #[test]
    fn interpret_stdin_poll_handles_ready_eof_hangup_error_and_timeout() {
        let timer = Event {
            userdata: USERDATA_TIMER,
            ..Event::zeroed()
        };
        assert_eq!(interpret_stdin_poll(&[timer]), PollStdin::Pending);

        let data = Event {
            userdata: USERDATA_STDIN,
            kind: EVENTTYPE_FD_READ,
            fd_readwrite: EventFdReadwrite {
                nbytes: 5,
                flags: 0,
            },
            ..Event::zeroed()
        };
        assert_eq!(interpret_stdin_poll(&[timer, data]), PollStdin::Ready);

        let regular_eof = Event {
            userdata: USERDATA_STDIN,
            kind: EVENTTYPE_FD_READ,
            fd_readwrite: EventFdReadwrite {
                nbytes: 0,
                flags: 0,
            },
            ..Event::zeroed()
        };
        assert_eq!(interpret_stdin_poll(&[regular_eof]), PollStdin::Ready);

        let hangup = Event {
            userdata: USERDATA_STDIN,
            kind: EVENTTYPE_FD_READ,
            fd_readwrite: EventFdReadwrite {
                nbytes: 0,
                flags: FD_READWRITE_HANGUP,
            },
            ..Event::zeroed()
        };
        assert_eq!(interpret_stdin_poll(&[hangup]), PollStdin::Ready);

        let err = Event {
            userdata: USERDATA_STDIN,
            error: 8,
            kind: EVENTTYPE_FD_READ,
            ..Event::zeroed()
        };
        assert_eq!(interpret_stdin_poll(&[err]), PollStdin::Failed);
    }

    #[test]
    fn read_stdin_with_does_not_read_when_pending() {
        let mut buf = [0u8; 16];
        let res = read_stdin_with(
            || PollStdin::Pending,
            |_| panic!("reader should not be called when pending"),
            &mut buf,
        );
        assert_eq!(res, StdinRead::Pending);
    }

    #[test]
    fn read_stdin_with_maps_ready_eof_pending_and_error() {
        let mut buf = [0u8; 16];
        let res = read_stdin_with(
            || PollStdin::Ready,
            |b| {
                b[..3].copy_from_slice(b"abc");
                FdRead::Bytes(3)
            },
            &mut buf,
        );
        assert_eq!(res, StdinRead::Bytes(NonZeroUsize::new(3).unwrap()));
        assert_eq!(&buf[..3], b"abc");

        assert_eq!(
            read_stdin_with(|| PollStdin::Ready, |_| FdRead::Bytes(0), &mut buf),
            StdinRead::Eof
        );
        assert_eq!(
            read_stdin_with(|| PollStdin::Ready, |_| FdRead::Pending, &mut buf),
            StdinRead::Pending
        );
        assert_eq!(
            read_stdin_with(|| PollStdin::Ready, |_| FdRead::Failed, &mut buf),
            StdinRead::Failed
        );
        assert_eq!(
            read_stdin_with(|| PollStdin::Failed, |_| FdRead::Bytes(1), &mut buf),
            StdinRead::Failed
        );
    }

    #[test]
    fn read_stdin_with_drains_5000_byte_os_read_across_two_calls_without_waiting() {
        let mut os_fd = vec![b'a'; 4999];
        os_fd.push(b'\n');
        let pos = std::cell::Cell::new(0usize);
        let mut buf = [0u8; 4096];
        let mut collected = Vec::new();

        let fake_poll = || {
            if pos.get() < os_fd.len() {
                PollStdin::Ready
            } else {
                PollStdin::Pending
            }
        };
        let fake_read = |dst: &mut [u8]| {
            let p = pos.get();
            let n = dst.len().min(os_fd.len() - p);
            dst[..n].copy_from_slice(&os_fd[p..p + n]);
            pos.set(p + n);
            FdRead::Bytes(n)
        };

        let first = read_stdin_with(fake_poll, fake_read, &mut buf);
        assert_eq!(first, StdinRead::Bytes(NonZeroUsize::new(4096).unwrap()));
        collected.extend_from_slice(&buf[..4096]);

        let second = read_stdin_with(fake_poll, fake_read, &mut buf);
        assert_eq!(second, StdinRead::Bytes(NonZeroUsize::new(904).unwrap()));
        collected.extend_from_slice(&buf[..904]);
        assert_eq!(collected, os_fd);

        let third = read_stdin_with(
            fake_poll,
            |_| panic!("nothing more until the program answers"),
            &mut buf,
        );
        assert_eq!(third, StdinRead::Pending);
    }

    #[test]
    fn wait_step_drives_run_to_end_over_fake_host() {
        let bytes = include_bytes!("../../../../fixtures/cli/stdin-one-line.agcb");
        let mut vm = Vm::load(bytes).unwrap();
        let mut host = FakeHost::new().with_stdin_script(vec![
            StdinEvent::Pending,
            StdinEvent::Chunk(b"hello\n".to_vec()),
        ]);
        let mut plans = Vec::new();
        let exit = run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
            wait_step(host, wait, |host, plan| {
                plans.push(plan);
                if let WaitPlan::Poll {
                    timeout_ns: Some(dt),
                    ..
                } = plan
                {
                    let target = host.now_ns().saturating_add(dt);
                    host.wait_for(Some(target));
                } else {
                    host.wait_for(None);
                }
            });
        })
        .unwrap();
        assert_eq!(exit, Exit::Code(0));
        assert_eq!(host.stdout(), b"hello\n");
        assert_eq!(
            plans,
            vec![WaitPlan::Poll {
                timeout_ns: None,
                stdin: true,
            }]
        );
    }
}
