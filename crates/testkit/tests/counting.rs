//! Proves that `Counting` tracks live bytes, peak and limit per thread so
//! allocations on another thread do not affect a count.

use std::sync::mpsc;
use std::thread;

use micro_ports::Memory;
use micro_testkit::{Counting, FakeHost};

#[global_allocator]
static COUNTING: Counting = Counting;

#[test]
fn available_reports_remaining_bytes_and_unlimited() {
    let host = FakeHost::new();
    assert_eq!(Counting::available(), usize::MAX);
    assert_eq!(host.available(), usize::MAX);
    Counting::with_limit(4096, || {
        assert_eq!(host.available(), 4096);
        let buf = vec![0_u8; 1024];
        std::hint::black_box(&buf);
        assert!(host.available() <= 3072);
        drop(buf);
        assert_eq!(host.available(), 4096);
    });
    assert_eq!(host.available(), usize::MAX);
}

#[test]
fn allocations_on_another_thread_do_not_change_a_count_or_limit() {
    let (go_tx, go_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let other = thread::spawn(move || {
        go_rx.recv().unwrap();
        let buf = vec![1_u8; 1 << 20];
        std::hint::black_box(&buf);
        done_tx.send(()).unwrap();
        drop(buf);
    });

    let (extra, ()) = Counting::peak_of(|| {
        Counting::with_limit(1024, || {
            go_tx.send(()).unwrap();
            done_rx.recv().unwrap();
        });
    });
    other.join().unwrap();
    assert!(
        extra < 4096,
        "other thread's 1 MiB allocation leaked into this thread's peak: {extra}"
    );
}
