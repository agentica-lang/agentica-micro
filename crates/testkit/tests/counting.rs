//! Proves that `Counting` tracks live bytes, peak and limit per thread so
//! allocations on another thread do not affect a count.

use std::sync::mpsc;
use std::thread;

use micro_ports::Memory;
use micro_testkit::{Counting, FakeHost};

#[global_allocator]
static COUNTING: Counting = Counting;

#[test]
fn allocations_on_another_thread_do_not_change_a_count_or_limit() {
    let (go_tx, go_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let other = thread::spawn(move || {
        go_rx.recv().unwrap();
        let buf = vec![1_u8; 1 << 20];
        std::hint::black_box(&buf);
        done_tx.send(FakeHost::new().available()).unwrap();
        drop(buf);
    });

    let (extra, other_available) = Counting::peak_of(|| {
        Counting::with_limit(1024, || {
            go_tx.send(()).unwrap();
            done_rx.recv().unwrap()
        })
    });
    other.join().unwrap();
    assert_eq!(other_available, usize::MAX);
    assert!(
        extra < 4096,
        "other thread's 1 MiB allocation leaked into this thread's peak: {extra}"
    );
}

#[test]
fn fake_host_reports_remaining_heap_on_the_calling_thread() {
    let host = FakeHost::new();
    for (room, size) in [(64, 16), (32, 32)] {
        let (initial, allocated, rejected, after_rejection, freed) =
            Counting::with_limit(room, || {
                let initial = host.available();
                let mut buffer = Vec::<u8>::new();
                buffer.try_reserve_exact(size).unwrap();
                std::hint::black_box(&buffer);
                let allocated = host.available();
                let rejected = Vec::<u8>::new().try_reserve_exact(room - size + 1);
                let after_rejection = host.available();
                drop(buffer);
                (
                    initial,
                    allocated,
                    rejected,
                    after_rejection,
                    host.available(),
                )
            });
        assert!(rejected.is_err());
        assert_eq!(
            (initial, allocated, after_rejection, freed),
            (room, room - size, room - size, room)
        );
        assert_eq!(host.available(), usize::MAX);
    }
}
