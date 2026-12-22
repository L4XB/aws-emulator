// SPDX-License-Identifier: CC0-1.0

//! On hosts without thread rusage, the sample must fall between process samples.
#![cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd")))]

#[test]
fn process_fault_counter_bounds_the_fallback() {
    use python_guest_substrate::{faulted_bytes, process_faulted_bytes};
    let before = process_faulted_bytes();
    let sample = faulted_bytes();
    let after = process_faulted_bytes();
    assert!(sample > 0 && (before..=after).contains(&sample));
}
