use std::num::NonZeroU64;
use tk_search_api::{Budget, StopToken};

#[test]
fn cancellation_reaches_worker_without_touching_next_job() {
    let original = StopToken::default();
    let worker = original.clone();
    let next = StopToken::default();
    assert!(!original.cancelled());
    std::thread::spawn(move || worker.cancel()).join().unwrap();
    assert!(original.cancelled());
    assert!(!next.cancelled());
}

#[test]
fn zero_limits_are_not_representable() {
    assert!(NonZeroU64::new(0).is_none());
    let value = NonZeroU64::new(100).unwrap();
    assert_ne!(Budget::Nodes(value), Budget::Millis(value));
}
